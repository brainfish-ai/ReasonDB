# Step 2: join ./server.log (cascade scores) with ./llm_verdicts.json; prints score distributions and a threshold sweep.
import json,re,statistics as st
log=open('./server.log').read()
ver=json.load(open('./llm_verdicts.json'))
rel={v['query']:{x['id'] for x in v['relevant']} for v in ver}
batches=[]
for m in re.finditer(r'Rerank cascade scores, query: (.*?)\n.*?candidates: (\d+), scores: \[(.*?)\]\n\s+at',log,re.S):
    q=m.group(1).strip(); n=int(m.group(2))
    sc=[(a,float(b)) for a,b in re.findall(r'\("([^"]+)", ([-\d.e]+)\)',m.group(3))]
    batches.append((q,sc))
print(len(batches),'batches')
allrel=[];allnon=[]
rows=[]
for q,sc in batches:
    R=rel.get(q,set())
    r=[s for i,s in sc if i in R]; n=[s for i,s in sc if i not in R]
    allrel+=r; allnon+=n
    rows.append((q[:38],len(sc),sc[0][1],len(r),max(r) if r else None, st.mean(r) if r else None, st.mean(n) if n else None))
for x in rows: print("%-38s n=%2d top=%6.2f rel=%d relmax=%s relmean=%s nonmean=%s"%(x[0],x[1],x[2],x[3],'%.2f'%x[4] if x[4] is not None else '-','%.2f'%x[5] if x[5] is not None else '-','%.2f'%x[6] if x[6] is not None else '-'))
def pct(a,p): a=sorted(a); return a[min(len(a)-1,int(p*len(a)))]
for name,a in(('relevant',allrel),('not',allnon)):
    print(name,len(a),'min %.2f p10 %.2f p25 %.2f p50 %.2f p75 %.2f p90 %.2f max %.2f'%(min(a),pct(a,.1),pct(a,.25),pct(a,.5),pct(a,.75),pct(a,.9),max(a)))
# histogram
bins=[-20,-6,-4,-2,0,1,2,3,4,5,6,7,8,20]
print('bin   rel  non')
for lo,hi in zip(bins,bins[1:]):
    print('[%3d,%3d) %3d %3d'%(lo,hi,sum(lo<=x<hi for x in allrel),sum(lo<=x<hi for x in allnon)))
# policy sim: batch top-score threshold T, accept in confident batches those score>=A
tot=sum(len(sc) for q,sc in batches)
print('policy: T (top-score escalate below), A (accept cutoff in confident batches)')
for T in [0.55,2,3,4,5,5.5,6,6.5,7,7.5,8,8.5,9]:
    esc=sum(len(sc) for q,sc in batches if sc[0][1]<T)
    nb=sum(1 for q,sc in batches if sc[0][1]<T)
    out=[]
    for A in (0.3,2,4,T):
        tp=fp=fn=0
        for q,sc in batches:
            R=rel.get(q,set())
            if sc[0][1]<T: continue
            for i,s in sc:
                a=s>=A; r=i in R
                tp+=a and r; fp+=a and not r; fn+=(not a) and r
        out.append('A=%.1f tp%d fp%d fn%d'%(A,tp,fp,fn))
    print('T=%.2f esc_cands=%.1f%% esc_batches=%d/%d | '%(T,100*esc/tot,nb,len(batches))+' | '.join(out))
def auc(pos,neg):
    w=0
    for p in pos:
        for n in neg: w+= 1 if p>n else (0.5 if p==n else 0)
    return w/(len(pos)*len(neg))
print('candidate-level AUC (reranker score vs LLM-relevant): %.3f'%auc(allrel,allnon))
# within-batch rank: for batches with relevant nodes, rank of best relevant
ranks=[];
for q,sc in batches:
    R=rel.get(q,set())
    for k,(i,s) in enumerate(sc):
        if i in R: ranks.append(k+1)
print('rank of LLM-relevant nodes within reranked batch: median',st.median(ranks),'top5 share %.0f%%'%(100*sum(r<=5 for r in ranks)/len(ranks)),'top10 %.0f%%'%(100*sum(r<=10 for r in ranks)/len(ranks)))
bt_pos=[sc[0][1] for q,sc in batches if any(i in rel.get(q,set()) for i,s in sc)]
bt_neg=[sc[0][1] for q,sc in batches if not any(i in rel.get(q,set()) for i,s in sc)]
print('batches with relevant',len(bt_pos),'without',len(bt_neg),'top-score AUC(batch has relevant) %.3f'%auc(bt_pos,bt_neg), 'mean top rel %.2f non %.2f'%(st.mean(bt_pos),st.mean(bt_neg)))
print('batch top scores sorted',sorted(round(sc[0][1],2) for q,sc in batches))
# margin features: top - median
import math
def feat(sc): 
    v=[s for i,s in sc]; return v[0]-st.median(v)
print('margin AUC %.3f'%auc([feat(sc) for q,sc in batches if any(i in rel.get(q,set()) for i,s in sc)],[feat(sc) for q,sc in batches if not any(i in rel.get(q,set()) for i,s in sc)]))
