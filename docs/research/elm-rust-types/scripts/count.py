import sys, xml.etree.ElementTree as ET, os, collections
d=sys.argv[1]; XS='{http://www.w3.org/2001/XMLSchema}'
types={}
for f in ['types.xsd','expression.xsd','clinicalexpression.xsd','library.xsd','cqlannotations.xsd']:
    root=ET.parse(os.path.join(d,f)).getroot()
    for ct in root.findall(XS+'complexType'):
        n=ct.get('name'); base=None
        for ext in ct.iter():
            if ext.tag in (XS+'extension',XS+'restriction') and ext.getparent if False else ext.tag in (XS+'extension',XS+'restriction'):
                base=ext.get('base'); break
        types[n]=dict(file=f,abstract=ct.get('abstract')=='true',base=base)
def anc(n):
    out=[]
    while n in types and types[n]['base']:
        b=types[n]['base'].split(':')[-1]; out.append(b); n=b
    return out
tot=len(types); print('total named complexTypes',tot)
print('abstract',sorted(n for n,t in types.items() if t['abstract']))
expr=[n for n in types if 'Expression' in anc(n)]
print('Expression descendants',len(expr),'concrete',len([n for n in expr if not types[n]['abstract']]))
ts=[n for n in types if 'TypeSpecifier' in anc(n)]
print('TypeSpecifier desc',ts)
el=[n for n in types if 'Element' in anc(n) and 'Expression' not in anc(n) and n!='Expression']
print('Element non-expression',len(el),sorted(el))
print('no Element ancestry',sorted(n for n in types if 'Element' not in anc(n) and n!='Element'))
for f in sorted(set(t['file'] for t in types.values())):
    print(f, len([1 for t in types.values() if t['file']==f]))
bases=collections.Counter(anc(n)[0] if anc(n) else None for n in expr)
print(bases.most_common(15))
