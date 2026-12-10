import re,glob,collections
sizes=collections.defaultdict(collections.Counter)
def shape(op,args):
    a=args
    a=re.sub(r'\b[IS]:', lambda m:m.group(0), a)
    a=re.sub(r'L_\d+','LBL',a)
    a=re.sub(r'#-?\d+', lambda m: '#'+cls(int(m.group(0)[1:])), a)
    a=re.sub(r'@RW(\d)\+-?\d+', lambda m:'@RW%s+%s'%(m.group(1),dcls(int(m.group(0).split('+')[1]))), a)
    a=re.sub(r'@RL(\d)\+-?\d+', lambda m:'@RL%s+%s'%(m.group(1),dcls(int(m.group(0).split('+')[1]))), a)
    a=re.sub(r'(?<![#\w])_\w+(\+\d+)?', 'SYM', a)
    a=re.sub(r'#_\w+(\+\d+)?', '#SYM', a)
    a=re.sub(r'LI_\d+(\+\d+)?','SYM',a)
    a=re.sub(r'LS_\d+(\+\d+)?','SYM',a)
    a=re.sub(r'SYM:\d','SYM:B',a)
    return op+' '+a
def cls(v):
    if 0<=v<=15: return 'n4'
    if -128<=v<=255: return 'n8'
    if -32768<=v<=65535: return 'n16'
    return 'n32'
def dcls(v):
    return 'd8' if -128<=v<=127 else 'd16'
for f in glob.glob('*.lst'):
    for l in open(f,encoding='latin1'):
        m=re.match(r'CO ([0-9A-F]{6}) ([0-9A-F]+)\s+.*?\d+\s+(\S+)\s*(.*)$',l.rstrip())
        if not m: continue
        op=m.group(3); args=m.group(4).strip()
        if op.startswith('.') : continue
        n=len(m.group(2))//2
        sizes[shape(op,args)][n]+=1
amb=0
for k in sorted(sizes):
    c=sizes[k]
    if len(c)>1: amb+=1; print('AMBIG',k,dict(c))
print(len(sizes),'shapes',amb,'ambiguous')
import json
json.dump({k:c.most_common(1)[0][0] for k,c in sizes.items()},open('sizes.json','w'),indent=0,sort_keys=True)
