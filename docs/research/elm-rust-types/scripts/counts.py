import sys,os,glob,xml.etree.ElementTree as ET,collections
XS='{http://www.w3.org/2001/XMLSchema}'
T={};anon=0;simple=0
for f in sorted(glob.glob(os.path.join(sys.argv[1],'*.xsd'))):
    b=os.path.basename(f)
    if b in('modelinfo.xsd','types.xsd'): continue
    r=ET.parse(f).getroot()
    simple+=len(r.findall(XS+'simpleType'))
    for ct in r.findall(XS+'complexType'):
        base=None
        cc=ct.find(XS+'complexContent')
        if cc is not None:
            for k in ('extension','restriction'):
                e=cc.find(XS+k)
                if e is not None and e.get('base'): base=e.get('base').split(':')[-1]
        assert ct.get('name') not in T, ct.get('name')
        T[ct.get('name')]=dict(base=base,abstract=ct.get('abstract')=='true',mixed=ct.get('mixed')=='true')
        anon+=sum(1 for e in ct.iter(XS+'element') if e.find(XS+'complexType') is not None)
def chain(n):
    c=[n]
    while T[n]['base'] in T: n=T[n]['base']; c.append(n)
    return c
conc=lambda root:[n for n in T if root in chain(n) and not T[n]['abstract']]
d={n:len(chain(n))-1 for n in T}
md=max(d.values())
print('named',len(T),'abstract',sum(t['abstract'] for t in T.values()),'anon',anon,'simpleTypes',simple)
print('abstract:',sorted(n for n in T if T[n]['abstract']))
print('concrete Expression',len(conc('Expression')),'TypeSpecifier',len(conc('TypeSpecifier')),'Element',len(conc('Element')),'non-Element named',len([n for n in T if 'Element' not in chain(n)]))
print('by immediate base (concrete Expression):',collections.Counter(T[n]['base'] for n in conc('Expression')))
print('max depth',md,'eg',[' < '.join(chain(n)) for n in T if d[n]==md][:2], 'count at max', sum(1 for v in d.values() if v==md))
print('depth hist',sorted(collections.Counter(d.values()).items()))
print('mixed',[n for n in T if T[n]['mixed']])
