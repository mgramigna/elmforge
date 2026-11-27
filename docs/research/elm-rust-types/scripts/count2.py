import sys, xml.etree.ElementTree as ET, os, collections
d=sys.argv[1]; XS='{http://www.w3.org/2001/XMLSchema}'
types={}
for f in ['expression.xsd','clinicalexpression.xsd','library.xsd']:
    root=ET.parse(os.path.join(d,f)).getroot()
    for ct in root.findall(XS+'complexType'):
        base=None
        for e in ct.iter():
            if e.tag in (XS+'extension',XS+'restriction'): base=e.get('base'); break
        types[ct.get('name')]=dict(file=f,abstract=ct.get('abstract')=='true',base=base and base.split(':')[-1], attrs=[a.get('name') for a in ct.iter(XS+'attribute')], elems=[e.get('name') for e in ct.iter(XS+'element')])
def anc(n):
    out=[]
    while n in types and types[n]['base']:
        n=types[n]['base']; out.append(n)
    return out
print('named complexTypes (elm ns):',len(types), 'abstract:',sorted(n for n,t in types.items() if t['abstract']))
expr=[n for n in types if 'Expression' in anc(n)]
conc=[n for n in expr if not types[n]['abstract']]
print('Expression descendants',len(expr),'concrete',len(conc))
c=collections.Counter(anc(n)[0] for n in conc); print(c.most_common())
other=[n for n in types if n not in expr and n!='Expression']
print('non-expression',len(other),sorted(other))
for k in ['Element','Expression','Literal','FunctionRef','Retrieve','Query','Property','AliasedQuerySource','ExpressionDef','FunctionDef','Interval','Instance','Tuple','Search','Round','Message','Sort','ByColumn','Case','Date','IncludeElement','ValueSetDef']:
    if k in types: print(k, types[k]['base'], 'attrs',types[k]['attrs'],'elems',types[k]['elems'])
print('concrete list:', ' '.join(sorted(conc)))
