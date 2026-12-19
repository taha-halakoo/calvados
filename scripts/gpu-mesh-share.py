import re,sys,html,collections
exec(open(sys.argv[1]).read().split("print('calvados intervals'")[0].replace("s=open(sys.argv[1]).read()","s=open(sys.argv[2]).read()"))
iv.sort(key=lambda x:x[0])
span=(iv[-1][0]-iv[0][0])/1e6
tot=collections.Counter(); n=collections.Counter()
for i,(a,d,ch,lab,e) in enumerate(iv):
    if ch!='Compute': continue
    # next interval that starts after this one's start, skipping other computes overlapping
    nxt=next((x for x in iv[i+1:i+6] if x[0]>=a and x[2]!='Compute'),None)
    gap=(nxt[0]-(a+d))/1e3 if nxt else 1e9
    k='compute followed within 50us by vertex work (mesh-fallback-like)' if nxt and nxt[2]=='Vertex' and gap<50 else 'other compute'
    tot[k]+=d; n[k]+=1
fr=span/100.0
print(f'{sys.argv[2].split("/")[-1]}: span {span:.0f} ms (~{fr:.0f} frames of ~100 ms)')
for k,v in tot.items(): print(f'  {k}: {v/1e6:.0f} ms total, {v/1e6/fr:.1f} ms a frame, {n[k]/fr:.0f} jobs a frame, mean {v/1e3/max(n[k],1):.0f} us')
