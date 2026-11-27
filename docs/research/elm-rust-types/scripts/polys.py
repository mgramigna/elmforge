import sys,os,glob,xml.etree.ElementTree as ET,collections
XS='{http://www.w3.org/2001/XMLSchema}'
T={};E=collections.defaultdict(set)
for f in sorted(glob.glob(os.path.join(sys.argv[1],'*.xsd'))):
    b=os.path.basename(f)
    if b in('modelinfo.xsd','types.xsd'): continue
    r=ET.parse(f).getroot()
    for ct in r.findall(XS+'complexType'):
        base=None
        for e in ct.iter():
            if e.tag in (XS+'extension',XS+'restriction') and e.get('base'): base=e.get('base').split(':')[-1]; break
        T[ct.get('name')]=dict(base=base,abstract=ct.get('abstract')=='true')
    for el in r.iter(XS+'element'):
        if el.get('type'): E[el.get('type').split(':')[-1]].add(el.get('name'))
kids=collections.defaultdict(list)
for n,t in T.items():
    if t['base'] in T: kids[t['base']].append(n)
conc=[n for n in T if not T[n]['abstract'] and kids[n]]
print('concrete-with-subtypes:',{n:kids[n] for n in conc})
print('declared element types that are polymorphic (have subtypes):',sorted(t for t in E if kids.get(t)))
print('elements typed with concrete-with-subtypes:',{t:sorted(E[t]) for t in conc if t in E})
print('n roots:',[n for n in T if T[n]['base'] not in T])
