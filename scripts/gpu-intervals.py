#!/usr/bin/env python3
# Summarises a Metal System Trace GPU-interval export (calvados's ~/Games/calvados/profiles/gpu-*.xml):
# calvados's GPU busy time, by channel, the length histogram, the longest intervals, and one
# frame laid out in time order. Usage: scripts/gpu-intervals.py <gpu-....xml>

import re,sys,collections,html
s=open(sys.argv[1]).read()
val={}   # id -> (fmt, raw text)
for m in re.finditer(r'<([\w-]+) id="(\d+)" fmt="([^"]*)"(?:>([^<]*)<)?',s):
    val[m.group(2)]=(html.unescape(m.group(3)), m.group(4))
def field(row,tag,raw=False):
    m=re.search(r'<'+tag+r' (?:id="(\d+)"|ref="(\d+)")',row)
    if not m: return None
    v=val.get(m.group(1) or m.group(2))
    if not v: return None
    return v[1] if raw else v[0]
rows=s.split('<row>')[1:]
iv=[]
for r in rows:
    # process: first <process> tag directly (may be inside label); take the one after gpu-state
    pm=re.findall(r'<process (?:id="(\d+)"|ref="(\d+)")',r)
    procs=[val.get(a or b,('',None))[0] for a,b in pm]
    if not any('calvados' in p for p in procs): continue
    start=int(field(r,'start-time',True) or 0); dur=int(re.search(r'<duration (?:id="\d+" fmt="[^"]*">(\d+)<|ref="(\d+)")',r).group(1) or val[re.search(r'<duration (?:id="\d+" fmt="[^"]*">(\d+)<|ref="(\d+)")',r).group(2)][1])
    ch=field(r,'gpu-channel-name')
    lab=field(r,'formatted-label') or ''
    enc=re.search(r'<metal-encoder-id (?:id="\d+" fmt="[^"]*">(\d+)<|ref="(\d+)")',r)
    e=(enc.group(1) or val.get(enc.group(2),('', ''))[1]) if enc else ''
    iv.append((start,dur,ch,lab,e))
print('calvados intervals',len(iv))
if not iv: sys.exit()
t0=min(a for a,*_ in iv); t1=max(a+d for a,d,*_ in iv); span=(t1-t0)/1e6
# union busy
ev=sorted((a,a+d) for a,d,*_ in iv); busy=0; cs,ce=ev[0]
for a,b in ev[1:]:
    if a>ce: busy+=ce-cs; cs,ce=a,b
    else: ce=max(ce,b)
busy+=ce-cs
print(f'span {span:.0f} ms, GPU busy (union) {busy/1e6:.0f} ms = {100*busy/1e6/span:.0f}%')
bych=collections.Counter(); n=collections.Counter()
for a,d,ch,lab,e in iv: bych[ch]+=d; n[ch]+=1
for k,v in bych.most_common(): print(f'  {k:10s} {v/1e6:8.1f} ms summed, {n[k]} intervals, mean {v/1e3/n[k]:.1f} us')
# duration histogram
bins=[0,20e3,100e3,500e3,1e6,5e6,20e6,1e12]; h=collections.Counter(); hs=collections.Counter()
for a,d,ch,lab,e in iv:
    for i in range(len(bins)-1):
        if bins[i]<=d<bins[i+1]: h[i]+=1; hs[i]+=d; break
print('interval length histogram (count, summed ms):')
for i in range(len(bins)-1): print(f'  {bins[i]/1e3:>8.0f}-{bins[i+1]/1e3:<10.0f}us  {h[i]:7d}  {hs[i]/1e6:8.1f} ms')
print('longest 25 intervals:')
for a,d,ch,lab,e in sorted(iv,key=lambda x:-x[1])[:25]: print(f'  {d/1e6:7.2f} ms  {ch:9s} t={(a-t0)/1e6:7.1f}  {lab[:80]}')
# one frame: from one big compute to the next
big=sorted([x for x in iv if x[2]=='Compute' and x[1]>15e6],key=lambda x:x[0])
fa,fb=big[3][0],big[4][0]
fr=sorted([x for x in iv if fa<=x[0]<fb],key=lambda x:x[0])
print(f'\n== one frame: {(fb-fa)/1e6:.1f} ms, {len(fr)} intervals')
agg=collections.Counter(); cnt=collections.Counter()
for a,d,ch,lab,e in fr: agg[ch]+=d; cnt[ch]+=1
print({k:(round(v/1e6,1),cnt[k]) for k,v in agg.items()})
# run-length summary in time order: merge consecutive same-channel intervals
runs=[]
for a,d,ch,lab,e in fr:
    if runs and runs[-1][0]==ch: runs[-1][1]+=1; runs[-1][2]+=d; runs[-1][4]=max(runs[-1][4],d)
    else: runs.append([ch,1,d,a,d])
print('time-ordered runs (channel x count: summed ms, longest ms), runs over 0.3 ms:')
for ch,c,d,a,mx in runs:
    if d>3e5: print(f'  t={(a-fa)/1e6:6.1f}  {ch:9s} x{c:<4d} {d/1e6:6.2f} ms (longest {mx/1e6:.2f})')
# compute interval length distribution in this frame
cd=sorted([d for a,d,ch,*_ in fr if ch=='Compute'],reverse=True)
print('compute intervals in frame, longest 15 (ms):',[round(x/1e6,2) for x in cd[:15]])
print('compute: count >1ms',sum(1 for x in cd if x>1e6),' 0.1-1ms',sum(1 for x in cd if 1e5<x<=1e6),' <0.1ms',sum(1 for x in cd if x<=1e5), ' sum<1ms', round(sum(x for x in cd if x<=1e6)/1e6,1))
