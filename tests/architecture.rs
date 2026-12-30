use std::path::Path;

fn sources_in(dir: &str) -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                // A `tests` directory under a module is that module's test
                // code, split out of its file: not sources to hold to the
                // rules the inline `mod tests` is already exempt from.
                if path.file_name().is_some_and(|n| n == "tests") {
                    continue;
                }
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    out.push((path.display().to_string(), text));
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(Path::new(dir), &mut out);
    assert!(
        !out.is_empty(),
        "no sources found in {dir} — is the path right?"
    );
    out
}

/// Byte offset just past the `}` closing the block that starts at `s[0] == '{'`.
///
/// Counts braces only in real code: string, raw-string, and char literals and
/// comments are skipped, because a brace inside one is not a delimiter. A
/// naive counter is silently fooled by a fixture like `"unexpected { input"`,
/// which desyncs the depth and swallows every line after the test module —
/// the guard then passes no matter what it is pointed at.
fn end_of_block(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut depth = 0usize;

    while i < b.len() {
        match b[i] {
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i += s[i..].find('\n')? + 1;
            }
            // Block comment; Rust nests these.
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let mut nest = 1usize;
                i += 2;
                while i < b.len() && nest > 0 {
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                        nest += 1;
                        i += 2;
                    } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                        nest -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            // Raw string: r"…", r#"…"#, br##"…"##, and so on.
            b'r' | b'b' if raw_string_start(b, i).is_some() => {
                let (hashes, body) = raw_string_start(b, i)?;
                let mut close = String::with_capacity(hashes + 1);
                close.push('"');
                for _ in 0..hashes {
                    close.push('#');
                }
                i = body + s[body..].find(&close)? + close.len();
            }
            b'"' => {
                i += 1;
                while i < b.len() {
                    match b[i] {
                        b'\\' => i += 2,
                        b'"' => {
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
            }
            // Char literal, distinguished from a lifetime (`'a`) by the
            // closing quote.
            b'\'' => {
                let end = if b.get(i + 1) == Some(&b'\\') {
                    // Escape: step over the escaped character before looking
                    // for the closer, or `'\''` finds its own escaped quote.
                    s[i + 3..].find('\'').map(|n| i + 3 + n + 1)
                } else if b.get(i + 2) == Some(&b'\'') {
                    Some(i + 3)
                } else {
                    None
                };
                i = end.unwrap_or(i + 1);
            }
            _ => i += 1,
        }
    }
    None
}

/// If a raw-string literal starts at `i`, return `(hash count, body offset)`.
fn raw_string_start(b: &[u8], i: usize) -> Option<(usize, usize)> {
    let mut j = i;
    if b[j] == b'b' {
        j += 1;
    }
    if b.get(j) != Some(&b'r') {
        return None;
    }
    j += 1;
    let hashes_start = j;
    while b.get(j) == Some(&b'#') {
        j += 1;
    }
    if b.get(j) != Some(&b'"') {
        return None;
    }
    Some((j - hashes_start, j + 1))
}

/// Find the next `#[cfg(test)]` marker that is real code — not a substring
/// inside a string literal, and not inside a comment.
///
/// Two rules, and both are needed. A real attribute sits alone at the start of
/// its line, which rules out a match inside a fixture string. And it is not
/// commented out — a marker at a line start inside a `/* … */` block matches
/// the first rule perfectly, then `without_tests` takes the real item after it
/// for a test's and cuts it out, with any violation in it. That is the same
/// blind-guard failure this file has already produced twice.
fn find_marker(text: &str) -> Option<usize> {
    let mut offset = 0usize;
    // Depth of `/* … */` nesting carried ACROSS lines.
    let mut block_depth = 0usize;

    for line in text.split_inclusive('\n') {
        let indent = line.len() - line.trim_start().len();

        if block_depth == 0 && line.trim_start().starts_with("#[cfg(test)]") {
            return Some(offset + indent);
        }

        // Advance comment state over this line: count block openers and
        // closers, and stop at a line comment (which cannot open a block).
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i + 1 < bytes.len() {
            if block_depth == 0 && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                break;
            } else if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                block_depth += 1;
                i += 2;
            } else if bytes[i] == b'*' && bytes[i + 1] == b'/' && block_depth > 0 {
                block_depth -= 1;
                i += 2;
            } else {
                i += 1;
            }
        }

        offset += line.len();
    }
    None
}

/// Strip test modules: a test may legitimately reach for anything.
fn without_tests(text: &str) -> String {
    // Remove each `#[cfg(test)] mod … { … }` block by brace matching, rather
    // than truncating at the first marker. Truncating hides everything after
    // the test module — a violation placed below it would sail through, which
    // makes the whole suite unable to fail. An item with no block, such as
    // `mod tests;`, ends at its semicolon: the next brace is real code's.
    let mut out = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(marker) = find_marker(rest) {
        out.push_str(&rest[..marker]);
        let after = &rest[marker..];

        let Some(open) = after.find(['{', ';']) else {
            // No item follows: drop the remainder, nothing to scan.
            return out;
        };
        if after[open..].starts_with(';') {
            rest = &after[open + 1..];
            continue;
        }
        match end_of_block(&after[open..]) {
            Some(e) => rest = &after[open + e..],
            // Unbalanced braces: stop rather than risk scanning test code.
            None => return out,
        }
    }

    out.push_str(rest);
    out
}

/// Every component, by the name of its folder: all those under `src/` but
/// the shell, so that a new one is held to the rules without being listed.
fn components() -> Vec<String> {
    let entries = std::fs::read_dir("src").expect("src is listed").flatten();
    let names: Vec<String> = entries
        .filter(|entry| entry.path().is_dir() && entry.file_name() != "shell")
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    assert!(!names.is_empty(), "no component under src");
    names
}

#[test]
fn components_never_import_the_shell() {
    // Dependencies point inward. The shell knows the components; a component
    // that knows the shell has inverted the arrow.
    for name in components() {
        for (path, text) in sources_in(&format!("src/{name}")) {
            let body = without_tests(&text);
            assert!(
                !body.contains("crate::shell") && !body.contains("use super::super::shell"),
                "{path} imports the shell; components must not depend on the UI"
            );
        }
    }
}

#[test]
fn playback_never_imports_ratatui() {
    // The audio path must be testable without a terminal.
    for (path, text) in sources_in("src/playback") {
        let body = without_tests(&text);
        assert!(
            !body.contains("ratatui"),
            "{path} imports ratatui; playback must not depend on the UI toolkit"
        );
    }
}

#[test]
fn the_domain_depends_on_nothing_of_ours() {
    // domain/ is the core everything points at; it points at nothing.
    for (path, text) in sources_in("src/domain") {
        let body = without_tests(&text);
        for forbidden in ["crate::", "ratatui", "reqwest"] {
            assert!(
                !body.contains(forbidden),
                "{path} references {forbidden}; the domain must stay dependency-free"
            );
        }
    }
}

#[test]
fn component_internals_stay_crate_private() {
    // The design's whole argument for the facade is that internals are
    // `pub(crate)`, so nothing outside can couple to them. Without this test
    // that claim was decorative: every submodule was `pub mod`, and an example
    // was importing one from outside the crate — the exact coupling the
    // facade exists to prevent.
    for name in components() {
        // `main` and `tests/stderr.rs` reach into config for its paths and
        // its log, and domain is the core the others share, not a facade.
        if name == "config" || name == "domain" {
            continue;
        }
        let facade = format!("src/{name}/mod.rs");
        let Ok(text) = std::fs::read_to_string(&facade) else {
            panic!("{facade} is missing — did a module move?");
        };
        for (n, line) in without_tests(&text).lines().enumerate() {
            let code = line.split("//").next().unwrap_or("").trim();
            if let Some(rest) = code.strip_prefix("pub mod ") {
                let name = rest.trim_end_matches(';');
                panic!(
                    "{facade}:{} declares `pub mod {name};` — a component's \
                     submodules must be `pub(crate)` so only the facade's \
                     re-exports escape the crate",
                    n + 1
                );
            }
        }
    }
}

#[test]
fn no_unwrap_outside_tests_and_main() {
    // A panic in raw mode wrecks the user's shell.
    for (path, text) in sources_in("src") {
        if Path::new(&path).ends_with("main.rs") {
            continue;
        }
        let body = without_tests(&text);
        for (n, line) in body.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            assert!(
                !code.contains(".unwrap()"),
                "{path}:{} uses .unwrap(); return a Result instead",
                n + 1
            );
        }
    }
}

#[test]
fn a_new_version_takes_over_once_the_runtime_is_closed_on_every_system() {
    // Closing it is what waits for the tags, the export or the deletion
    // still being written, and the new version takes this process's place.
    // On macOS `app` ran in a runtime made around it, and updated first.
    let main = std::fs::read_to_string("src/main.rs").expect("main.rs is read");
    let app = &main[main.find("fn app()").expect("the app")..];
    let open = app.find('{').expect("a body");
    let app = &app[..open + end_of_block(&app[open..]).expect("its end")];
    let at = |call: &str| app.find(call).expect(call);
    assert!(
        at("close_runtime(") < at("update_and_restart("),
        "app() updates before it closes the runtime"
    );
    assert!(
        !app.contains("#[cfg("),
        "app() ends its own way on some system: leave to main() what differs"
    );
}

/// Only Windows has a browser to name, so no test of what is sent would
/// fail on the other two.
#[test]
fn the_sign_in_windows_browser_is_named_before_an_account_is_opened() {
    let main = std::fs::read_to_string("src/main.rs").expect("main.rs is read");
    let app = &main[main.find("fn app()").expect("the app")..];
    let code: Vec<&str> = (app.lines().map(str::trim))
        .filter(|line| !line.starts_with("//"))
        .collect();
    let at = |what: &str| code.iter().position(|l| l.contains(what)).expect(what);
    assert!(at("= webview::agent()") < at("agent::browse(browser)"));
    assert!(at("agent::browse(browser)") < at("Runtime::new()"));
}

#[test]
fn the_flake_takes_git_crates_from_the_lockfile() {
    // Cargo.lock names the commit of each. A hash copied into the flake is
    // that of one commit, and once a pin has moved past it Nix refuses to
    // build at all.
    let flake = std::fs::read_to_string("flake.nix").expect("flake.nix is read");
    assert!(
        flake.contains("allowBuiltinFetchGit = true;") && !flake.contains("outputHashes"),
        "flake.nix copies the hashes of the git crates by hand, and they go \
         stale at the next sonora pin"
    );
}

#[test]
fn run_loop_tests_start_on_a_paused_clock() {
    // `carry_out` waits 100 ms of quiet after every action: on the real clock
    // that is idle time, and it made the lib suite, and every mutant, five
    // times longer. A test that talks to a SessionServer over a real socket
    // needs the real clock, as a paused one moves past a reply in flight.
    let path = "src/shell/run.rs";
    let text = std::fs::read_to_string(path).expect("run.rs is read");
    for (at, _) in text.match_indices("#[tokio::test]") {
        let body = &text[at..];
        let body = body
            .find('{')
            .and_then(|open| end_of_block(&body[open..]).map(|end| &body[..open + end]))
            .expect("the test has a body");
        let line = text[..at].matches('\n').count() + 1;
        assert!(
            body.contains("SessionServer"),
            "{path}:{line}: write #[tokio::test(start_paused = true)], as only a \
             test talking to a SessionServer needs the real clock"
        );
    }
}

/// A workflow cut into what stands above its jobs, and the text of each.
fn workflow(path: &Path) -> (String, Vec<String>) {
    let text = std::fs::read_to_string(path)
        .expect("the workflow is read")
        // As a Windows checkout ends its lines, and as dist, which writes
        // release.yml, quotes its permissions.
        .replace("\r\n", "\n")
        .replace('"', "");
    let (head, rest) = text.split_once("\njobs:\n").expect("it has jobs");
    let mut jobs: Vec<String> = Vec::new();
    for line in rest.lines() {
        // A job's name stands two spaces in, and what it holds further in.
        let named = line.strip_prefix("  ").and_then(|l| l.chars().next());
        if named.is_some_and(char::is_alphabetic) {
            jobs.push(String::new());
        }
        if let Some(job) = jobs.last_mut() {
            *job += line;
            *job += "\n";
        }
    }
    (head.to_owned(), jobs)
}

#[test]
fn the_weekly_sonora_build_holds_no_write_token() {
    // It builds and runs whatever sonora's main is that morning, which
    // nobody here has read. Given a write token in the same job, that code
    // could replace the files of a release.
    let (head, jobs) = workflow(Path::new(".github/workflows/update-music.yml"));
    assert!(
        !head.contains(": write"),
        "every job of update-music.yml is given a write token:\n{head}"
    );
    let builds = |job: &&String| job.contains("cargo build") || job.contains("cargo test");
    let builds: Vec<&String> = jobs.iter().filter(builds).collect();
    assert!(!builds.is_empty(), "no job of update-music.yml builds");
    for job in builds {
        assert!(
            !job.contains(": write"),
            "a job that builds is given a write token:\n{job}"
        );
        assert!(
            job.contains("persist-credentials: false"),
            "a job that builds leaves its token in the checkout:\n{job}"
        );
    }
}

#[test]
fn actions_given_a_write_token_are_pinned_to_a_commit() {
    // Whoever owns an action can move its tag to other code, and the next
    // run hands that code the token. GitHub's own are trusted with it.
    let files = std::fs::read_dir(".github/workflows").expect("the workflows are listed");
    let mut seen = 0;
    for path in files.flatten().map(|file| file.path()) {
        let (head, jobs) = workflow(&path);
        // A job's own permissions stand in for the workflow's.
        let may_write = |job: &&String| match job.contains("\n    permissions:") {
            true => job.contains(": write"),
            false => head.contains(": write"),
        };
        for line in jobs.iter().filter(may_write).flat_map(|job| job.lines()) {
            let Some((_, action)) = line.split_once("uses: ") else {
                continue;
            };
            if action.starts_with("actions/") {
                continue;
            }
            let pin = action.split(['@', ' ']).nth(1).unwrap_or_default();
            assert!(
                pin.len() == 40 && pin.bytes().all(|b| b.is_ascii_hexdigit()),
                "{} gives a write token to {action}: name a commit, not {pin:?}",
                path.display()
            );
            seen += 1;
        }
    }
    assert!(seen > 0, "no workflow gives anyone's action a write token");
}

// The guard needs its own guard. A stripper that silently swallows the rest of
// a file makes every test above pass no matter what the code does, so these
// pin the two failure modes that have actually bitten: truncating at the marker,
// and counting braces that live inside literals.

#[test]
fn without_tests_keeps_code_after_a_test_module() {
    let src = concat!(
        "pub fn a() {}\n",
        "#[cfg(test)]\nmod tests { #[test] fn t() {} }\n",
        "use crate::shell::Bad;\n"
    );
    assert!(
        without_tests(src).contains("crate::shell::Bad"),
        "code after a test module must stay visible"
    );
}

#[test]
fn without_tests_keeps_the_code_after_a_test_only_item_without_a_block() {
    // A test-only module in its own file, or a constant, has no block to
    // take out, and the next one is real code's.
    for item in ["pub mod geometry;", "const PLAY: char = '>';"] {
        let real = "pub fn real() { x.unwrap(); }\nuse crate::shell::Bad;\n";
        let src = format!("#[cfg(test)]\n{item}\n{real}");
        assert_eq!(without_tests(&src).trim_start(), real, "after {item}");
    }
}

#[test]
fn without_tests_ignores_braces_inside_string_literals() {
    // An unbalanced brace in a fixture used to desync the depth counter and
    // swallow every line below it.
    let src = concat!(
        "#[cfg(test)]\nmod tests {\n",
        "    fn t() { let s = \"unexpected { input\"; }\n}\n",
        "use crate::shell::Bad;\n"
    );
    assert!(
        without_tests(src).contains("crate::shell::Bad"),
        "a brace inside a string must not be treated as a delimiter"
    );
}

#[test]
fn without_tests_ignores_braces_inside_raw_strings_and_comments() {
    let src = concat!(
        "#[cfg(test)]\nmod tests {\n",
        "    fn t() { let j = r#\"{\"a\": \"{\"}\"#; }\n",
        "    // a stray } in a comment\n}\n",
        "use crate::shell::Bad;\n"
    );
    assert!(
        without_tests(src).contains("crate::shell::Bad"),
        "raw strings and comments must not affect brace depth"
    );
}

#[test]
fn without_tests_ignores_a_marker_inside_a_block_comment() {
    // A commented-out marker sits at a line start just like a real attribute.
    // Treating it as real takes the item below it for a test's, which silently
    // hides the violation there.
    let src = concat!(
        "pub fn a() {}\n",
        "/*\n#[cfg(test)]\n*/\n",
        "use crate::shell::Bad;\n"
    );
    assert!(
        without_tests(src).contains("crate::shell::Bad"),
        "a marker inside a block comment must not strip the file"
    );
}

#[test]
fn without_tests_ignores_a_marker_inside_a_line_comment() {
    let src = concat!(
        "pub fn a() {}\n",
        "// #[cfg(test)]\n",
        "use crate::shell::Bad;\n"
    );
    assert!(
        without_tests(src).contains("crate::shell::Bad"),
        "a marker inside a line comment must not strip the file"
    );
}

#[test]
fn without_tests_still_finds_a_marker_after_a_block_comment_closes() {
    // The converse: comment state must not leak past the closing `*/`, or a
    // real test module after one would be scanned as production code.
    let src = concat!(
        "/* a comment */\n",
        "#[cfg(test)]\nmod tests { fn t() { let _ = x.unwrap(); } }\n",
        "use crate::shell::Bad;\n"
    );
    let body = without_tests(src);
    assert!(
        !body.contains(".unwrap()"),
        "the real test module must still be stripped"
    );
    assert!(
        body.contains("crate::shell::Bad"),
        "code after it must survive"
    );
}

#[test]
fn without_tests_handles_escaped_quote_char_literals() {
    // `'\''` is four bytes: a naive scan for the closing quote finds the
    // ESCAPED one and stops a byte early, leaving a stray quote to reprocess.
    let src = concat!(
        "#[cfg(test)]\nmod tests {\n",
        "    fn t() { let q = '\\''; let s = \"{\"; }\n}\n",
        "use crate::shell::Bad;\n"
    );
    assert!(
        without_tests(src).contains("crate::shell::Bad"),
        "an escaped-quote char literal must not desync the scan"
    );
}

#[test]
fn without_tests_still_removes_the_test_body() {
    let src = concat!(
        "pub fn a() {}\n",
        "#[cfg(test)]\nmod tests { fn t() { let _ = x.unwrap(); } }\n"
    );
    let body = without_tests(src);
    assert!(
        !body.contains(".unwrap()"),
        "test bodies must still be stripped"
    );
    assert!(body.contains("pub fn a()"), "real code must survive");
}

#[test]
fn without_tests_ignores_the_marker_inside_a_string_literal() {
    // A source file containing the literal text "#[cfg(test)]" inside a
    // string must not be mistaken for a real attribute — that would strip
    // everything below it, hiding violations.
    let src = concat!(
        "pub fn a() {}\n",
        "const MARKER: &str = \"#[cfg(test)]\";\n",
        "use crate::shell::Bad;\n"
    );
    assert!(
        without_tests(src).contains("crate::shell::Bad"),
        "a marker inside a string literal must not truncate the scan"
    );
}

#[test]
fn end_of_block_does_not_panic_on_a_stray_leading_close_brace() {
    assert_eq!(end_of_block("}"), None);
    assert_eq!(end_of_block("} { }"), None);
}

#[test]
fn without_tests_handles_two_test_modules() {
    let src = concat!(
        "#[cfg(test)]\nmod a { fn x() {} }\n",
        "pub fn between() {}\n",
        "#[cfg(test)]\nmod b { fn y() {} }\n",
        "use crate::shell::Bad;\n"
    );
    let body = without_tests(src);
    assert!(
        body.contains("pub fn between()"),
        "code between test modules survives"
    );
    assert!(
        body.contains("crate::shell::Bad"),
        "code after the last test module survives"
    );
}
