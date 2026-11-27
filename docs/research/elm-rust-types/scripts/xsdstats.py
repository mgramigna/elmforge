import sys, os, glob, xml.etree.ElementTree as ET, collections, json
XS='{http://www.w3.org/2001/XMLSchema}'
def load(d):
    types={}  # name -> dict
    simple={}
    elems=[]; subst=0; groups=0; attrs_total=0
    files=sorted(glob.glob(os.path.join(d,'*.xsd')))
    for f in files:
        if 'modelinfo' in f: continue
        r=ET.parse(f).getroot()
        tns=r.get('targetNamespace')
        for ct in r.findall(XS+'complexType'):
            n=ct.get('name'); base=None
            for tag in ('complexContent','simpleContent'):
                cc=ct.find(XS+tag)
                if cc is not None:
                    for k in ('extension','restriction'):
                        e=cc.find(XS+k)
                        if e is not None and e.get('base'): base=e.get('base').split(':')[-1]; kind=k
            types[n]=dict(base=base,abstract=ct.get('abstract')=='true',file=os.path.basename(f),ns=tns,
                attrs=[a.get('name') or a.get('ref') for a in ct.iter(XS+'attribute')],
                elems=[(e.get('name'),e.get('type'),e.get('maxOccurs'),e.get('minOccurs')) for e in ct.iter(XS+'element')],
                attrdefaults=[(a.get('name'),a.get('default')) for a in ct.iter(XS+'attribute') if a.get('default') is not None])
        for st in r.findall(XS+'simpleType'):
            simple[st.get('name')]=[e.get('value') for e in st.iter(XS+'enumeration')]
        for e in r.findall(XS+'element'):
            elems.append(e.get('name'))
            if e.get('substitutionGroup'): subst+=1
        subst+=sum(1 for e in r.iter(XS+'element') if e.get('substitutionGroup'))
        groups+=len(r.findall(XS+'group'))+len(r.findall(XS+'attributeGroup'))
    return types,simple,elems,subst,groups
def depth(types,n):
    d=0
    while types.get(n,{}).get('base') in types: n=types[n]['base']; d+=1
    return d
def chain(types,n):
    c=[n]
    while types.get(n,{}).get('base') in types: n=types[n]['base']; c.append(n)
    return c
def isexpr(types,n): return 'Expression' in chain(types,n)
d=sys.argv[1]
types,simple,elems,subst,groups=load(d)
ab=[n for n,t in types.items() if t['abstract']]
conc=[n for n,t in types.items() if not t['abstract']]
md=max(depth(types,n) for n in types)
deep=[ ' < '.join(chain(types,n)) for n in types if depth(types,n)==md]
expr=[n for n in types if isexpr(types,n)]
print(json.dumps(dict(dir=d,complexTypes=len(types),abstract=len(ab),concrete=len(conc),simpleTypes=len(simple),
  topLevelElements=elems,substitutionGroups=subst,groups=groups,maxDepth=md,deepest=deep[:4],
  exprSubtypes=len(expr),exprConcrete=len([n for n in expr if not types[n]['abstract']]),
  abstractNames=sorted(ab),
  byFile=collections.Counter(t['file'] for t in types.values()),
  depthHist=collections.Counter(depth(types,n) for n in types),
  attrDefaults=sorted({(n,a,v) for n,t in types.items() for a,v in t['attrdefaults']}),
  simple=simple),indent=1,default=str))
