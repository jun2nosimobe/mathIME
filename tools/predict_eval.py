"""予測変換 (Tab) の評価。単語の例 (term・term_new) の打鍵を半分 (3 字以上) まで打って Tab を押したとき、答えが何番目に出るかと、
上位 9 個のうち数学の文章に出ない語 (counts.tsv・phrases.tsv・settings/math/terms.tsv に無い語) の割合。

使い方: python -X utf8 tools/predict_eval.py tests/cases.tsv target/release/mk.exe [-v]   (-v で、数学の文章に出ない語の例も出す)
"""
import sys,subprocess,math,re,os
cases,exe=sys.argv[1],os.path.abspath(sys.argv[2])
vocab=set()
for l in open('data/src/counts.tsv',encoding='utf-8'): vocab.add(l.split('\t')[1])
for l in open('data/src/phrases.tsv',encoding='utf-8'): vocab.add(l.split('\t')[1])
for l in open('settings/math/terms.tsv',encoding='utf-8'):
    if not l.startswith('#') and '\t' in l: vocab.add(l.split('\t')[1])
rows=[]
for l in open(cases,encoding='utf-8'):
    p=l.rstrip('\n').split('\t')
    if p[0] in('term','term_new') and re.fullmatch('[a-z-]+',p[2]) and len(p[1])>=2:
        k=p[2]; n=max(3,math.ceil(len(k)/2))
        if n<len(k): rows.append((p[1],k[:n]))
out=subprocess.run([exe,'predict','-'],input='\n'.join(r[1] for r in rows)+'\n',capture_output=True,text=True,encoding='utf-8').stdout.splitlines()
assert len(out)==len(rows),(len(out),len(rows))
hit={1:0,3:0,9:0,18:0}; daily=0; shown=0; ex=[]
for (want,keys),line in zip(rows,out):
    c=line.split('\t',1)[1].split(' ') if '\t' in line and line.split('\t',1)[1] else []
    r=c.index(want)+1 if want in c else 99
    for k in hit: hit[k]+= r<=k
    top=c[:9]; shown+=len(top)
    d=[x for x in top if x not in vocab and not re.fullmatch('[A-Za-z]+',x)]
    daily+=len(d)
    if d: ex.append((keys,d[:4]))
N=len(rows)
print(f"{cases}: {N} 例  1番 {100*hit[1]/N:.1f}%  3番まで {100*hit[3]/N:.1f}%  9番まで {100*hit[9]/N:.1f}%  18番まで {100*hit[18]/N:.1f}%  上位9の数学の文章に出ない語 {100*daily/max(1,shown):.1f}% ({daily}/{shown})")
if '-v' in sys.argv:
    import random; random.seed(0)
    for k,d in random.sample(ex,min(25,len(ex))): print(' ',k,' '.join(d))
