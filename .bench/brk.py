#!/usr/bin/env python3
# brkm.py <worktree> <breaks.json> [name...] : breaks grouped, one of each feature per
# build, in try.sh's target folder. A failing test counts for the feature its name fits.
import json,os,re,signal,subprocess,sys
wt,path,*only=sys.argv[1:]
FITS={'fav':r'favouritesonly','sort':r'cardsorting|a_guest_followed|favourites_listing_that_fails','media':r'^(?!.*(autoplay|repeated_whole|radio)).*(mediakeys|desktop|shell::run|media_state)','auto':r'i_says_why|autoplay|repeated_whole|radio|shell::run','linux':r'.','rank':r'catalogue::session::tests::(?!the_best_match)','best':r'bestmatch|the_best_match|a_place_|deletion|tests::search','reset':r'^(?!.*(who_added|volume)).*(playback::queue|o_in_the_queue|the_queue_never_rests)','who':r'who_added|shared_playlist|spotify_playlist|shell::tests::sorting|tracklist','year':r'cardsorting|artist|collections','vol':r'volume|minus_and_zero|sleep_mark','genre':r'genre','youtube':r'favourite_goes_by|heart_given_to_a_video|day_a_song_was_liked','server':r'sessions_server',
 'lyrics':r'lyrics','radio':r'radio_answer|compared_with_a_hundred','discord':r'presence|discord',
 'silent':r'listening::link','code':r'sessionview|listening::tests','romaji':r'fuzzy',
 'history':r'playback::history|covers|queue_files|put_aside|of_an_address|cover_to_a_row|only_what_was_played|a_queue_saved'}
env=dict(os.environ) if os.environ.get('BENCH') else dict(os.environ,CARGO_TARGET_DIR=os.path.expanduser('~/.cache/sonora-tui-audit/target-try'),CARGO_BUILD_JOBS='4')
TESTS=os.environ.get('TESTS','--lib').split()
def git(*a): return subprocess.run(['git',*a],cwd=wt,capture_output=True,text=True).stdout
assert not git('status','--porcelain'),'not clean'
def run():
    p=subprocess.Popen(['nice','cargo','test','--locked',*TESTS],cwd=wt,env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,start_new_session=True)
    try: out,_=p.communicate(timeout=int(os.environ.get('LIMIT','300')))
    except subprocess.TimeoutExpired: os.killpg(p.pid,signal.SIGKILL); p.communicate(); return None,'HANG'
    ran=re.search(r'(\d+) passed; (\d+) failed',out)
    return sorted(set(re.findall(r'^test (\S+) \.\.\. FAILED',out,re.M))),(ran.group(0) if ran else 'NO RUN '+'\n'.join(l for l in out.splitlines() if re.match(r'error|  *-->',l))[:900])
B=json.load(open(path))
if only: B=[b for b in B if b['name'] in only]
byf={}
for b in B: byf.setdefault(b['feature'],[]).append(b)
failed,ran=run(); print('CONTROL',ran,failed,flush=True)
if failed or failed is None or ran.startswith('NO'): sys.exit(1)
alone=[b for b in B if b.get('alone')]
n=0
while any(byf.values()):
    batch=[l.pop(0) for l in byf.values() if l]; n+=1; done=[]
    for b in batch:
        p=os.path.join(wt,b['file']); s=open(p).read()
        if s.count(b['old'])!=1: print('SKIP',b['name'],s.count(b['old']),flush=True); continue
        open(p,'w').write(s.replace(b['old'],b['new'])); done.append(b)
    failed,ran=run()
    git('checkout','--','.')
    for b in done: subprocess.run(['touch',os.path.join(wt,b['file'])])
    if failed is None or ran.startswith('NO'):
        print('BATCH',n,ran[:900],[b['name'] for b in done],flush=True); continue
    left=set(failed)
    for b in done:
        mine=[t for t in failed if re.search(FITS[b['feature']],t)]; left-=set(mine)
        print('CAUGHT  ' if mine else 'SURVIVED',b['feature'],'|',b['name'],'|',' '.join(t.split('::')[-1][:70] for t in mine[:2]),flush=True)
    if left: print('  OTHERS',[t.split('::')[-1] for t in left][:6],flush=True)
print('CLEAN' if not git('status','--porcelain') else 'TREE DIFFERS',flush=True)
