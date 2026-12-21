"""評価の打鍵を短いつづりに直す。文の中の英字・数式の部分は触らない。

使い方: python -I tools/short_spelling.py 元.tsv 出力.tsv
"""
import re,sys
# 使う人の打ち方: si ti tu hu、しゃ は sha、ちゃ は tya、じ は ji
MAP=[('shi','si'),('chi','ti'),('tsu','tu'),('tch','tty'),('ch','ty'),('fu','hu')]
syl=r"(?:(?:[kstnhmyrwgzdbpfvjc]{1,2}|sh|ch|ts|[kgsztdnhbpmrj]y|tch|[kgstpzdbhfjmrc](?=[kgstpzdbhfjmrc])|x|xt|l|w?h|[td]h|[td]w|kw|gw)?[aiueo]|nn|n'?|-|[^a-zA-Z])"
def lits(w): return re.findall(r"\$\$?.*?\$\$?|\\[a-zA-Z]+|[A-Za-z][A-Za-z'-]*[A-Za-z]|[A-Za-z]",w)
def conv(want,keys,m):
    ls=lits(want); out=[]; pos=0
    pat="^"+"".join(f"((?:{syl})*?)({re.escape(l)})" for l in ls)+f"((?:{syl})*)$"
    g=re.match(pat,keys)
    if not g: return None
    for i,x in enumerate(g.groups()):
        if i%2==0:
            # $...$ は触らない
            for a,b in m: x=x.replace(a,b)
        out.append(x)
    return "".join(out)
src,dst=sys.argv[1:3]
bad=ch=n=0
with open(dst,'w',encoding='utf-8',newline='\n') as f:
    for l in open(src,encoding='utf-8'):
        if l.startswith('#'): f.write(l); continue
        p=l.rstrip('\n').split('\t'); n+=1
        r=conv(p[1],p[2],MAP)
        if r is None: bad+=1; continue
        ch+= r!=p[2]; p[2]=r; f.write('\t'.join(p)+'\n')
print(n,'bad',bad,'changed',ch)
