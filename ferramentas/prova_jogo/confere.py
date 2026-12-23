import math
def norm(f): return math.log2(f/20000)/11.5134+1 if f>0 else 0
def lh(a,b,t):
    n=norm(a)+(norm(b)-norm(a))*t
    return int(2**(n*11.5134-11.5134)*20000) if n>0 else 0
L=lambda a,b,t:a+(b-a)*t
def gg(d,s):
    m=d/s if s<1 else (d if d<=5 else 5+(d-5)/s)
    return 0 if m<=5 else min(0,-20*math.log10(m)-8+24.954*max(0,1-(m-5)/50))
pw=pn=0
w=0;wd=None;pior={};n=0
for l in open('saida.txt'):
    p=l.split()
    if p[0]=='D':
        s,d,m,a=map(float,p[1:]); e=abs(gg(d,s)-a)
        if e>w: w,wd=e,(s,d,a,gg(d,s))
    elif p[0]=='P':
        x,y,z,a,b,ox,oy,oz=map(float,p[1:]); pn+=1
        pw=max(pw,abs(x+a*32-ox),abs(y+b*32-oy),abs(z-oz))
    elif p[0]=='M':
        n+=1; t=float(p[1]); x=list(map(float,p[2:30])); o=list(map(float,p[31:]))
        mine=[L(x[0],x[1],t),lh(x[4],x[5],t),L(x[6],x[7],t)*100,lh(x[20],x[21],t),L(x[22],x[23],t)*100,L(x[10],x[11],t),L(x[12],x[13],t),lh(x[8],x[9],t),L(x[16],x[17],t),L(x[18],x[19],t),lh(x[14],x[15],t)]
        for i,(a,b) in enumerate(zip(mine,o)):
            e=abs(a-b)/max(1,abs(b)) if i in(1,3,7,10) else abs(a-b)
            if e>pior.get(i,(-1,))[0]: pior[i]=(round(e,5),round(a,3),b,round(t,3),(x[20],x[21]) if i==3 else '')
print(pn,'posicoes, pior diferenca %.4f m'%pw)
print('distancia: pior diferenca %.3f dB em %s'%(w,wd)); print(n,'misturas')
for i,k in enumerate('db lpf lpfQ hpf hpfQ eq0db eq0q eq0hz eq1db eq1q eq1hz'.split()): print(k,pior.get(i))
