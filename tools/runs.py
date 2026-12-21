# 名詞の続き (接頭詞を含む) を数える
import collections,sys,re
runs=collections.Counter(); tex=collections.Counter(); docs=collections.defaultdict(set); whole=collections.Counter()
ok=re.compile(r'^[\u4e00-\u9fff々ァ-ヶーぁ-ん]+$'); kanji=re.compile('[\u4e00-\u9fff]')
for line in open('data/src/tokens.tsv',encoding='utf-8'):
    kind,doc,hold,words=line.rstrip('\n').split('\t')
    ws=[w.split('/') for w in words.split(' ')]; ws=[w for w in ws if len(w)==4]
    i=0
    while i<len(ws):
        j=i
        while j<len(ws) and ws[j][2] in('名詞','接頭詞') and ok.match(ws[j][0]) and ws[j][1]: j+=1
        for a in range(i,j):
            for b in range(a+1,min(a+5,j)+1):
                t=''.join(w[0] for w in ws[a:b]); r=''.join(w[1] for w in ws[a:b])
                if len(t)>1: runs[t,r]+=1; whole[t,r]+=(a==i and b==j); tex[t,r]+=kind=='tex'; 
                if len(t)>1 and len(docs[t,r])<9: docs[t,r].add(doc)
        i=max(j,i+1)
with open('data/src/runs.tsv','w',encoding='utf-8',newline='\n') as f:
    for (t,r),n in runs.most_common():
        if (n>=3 and len(docs[t,r])>=2) or tex[t,r]>=2 or n>=10: f.write(f'{r}\t{t}\t{n}\t{tex[t,r]}\t{len(docs[t,r])}\t{whole[t,r]}\n')
print(len(runs))
