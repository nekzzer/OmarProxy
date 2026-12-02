#!/usr/bin/env python3
"""Generate exact semantic block-state/item mappings; -1 means unsupported."""
import json, urllib.request, pathlib
BASE='https://raw.githubusercontent.com/PrismarineJS/minecraft-data/master/data/pc/'
ROOT=pathlib.Path(__file__).resolve().parents[1]
def get(v,n):
    return json.load(urllib.request.urlopen(BASE+v+'/'+n+'.json'))
def states(block):
    props=block.get('states',[])
    for state_id in range(block['minStateId'],block['maxStateId']+1):
        offset=state_id-block['minStateId']; values=[]
        for prop in reversed(props):
            idx=offset%prop['num_values'];offset//=prop['num_values']
            choices=prop.get('values')
            value=choices[idx] if choices is not None else (['true','false'][idx] if prop['type']=='bool' else str(idx))
            values.append((prop['name'],str(value)))
        yield state_id,(block['name'],tuple(sorted(values)))
def main():
    versions=['1.21.4','1.21.11'];blocks={v:get(v,'blocks') for v in versions};items={v:get(v,'items') for v in versions}
    result={}
    for source,target in [versions,versions[::-1]]:
        target_states={key:i for b in blocks[target] for i,key in states(b)}
        blockmap=[-1]*(max(b['maxStateId'] for b in blocks[source])+1)
        for b in blocks[source]:
            for i,key in states(b):blockmap[i]=target_states.get(key,-1)
        target_items={x['name']:x['id'] for x in items[target]}
        itemmap=[-1]*(max(x['id'] for x in items[source])+1)
        for x in items[source]:itemmap[x['id']]=target_items.get(x['name'],-1)
        result[source+'->'+target]={'blocks':blockmap,'items':itemmap}
        print(source,target,'unsupported blocks',blockmap.count(-1),'items',itemmap.count(-1))
    (ROOT/'assets/mappings-1.21.4.json').write_text(json.dumps(result,separators=(',',':'))+'\n')
if __name__=='__main__': main()
