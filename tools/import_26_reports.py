#!/usr/bin/env python3
"""Import Mojang data-generator blocks.json/registries.json (26.3).
Never infer numeric IDs from alphabetic names. Runtime remains Rust-only.
Usage: python3 tools/import_26_reports.py REPORTS_DIRECTORY
"""
import argparse
import json
import pathlib
import urllib.request
from generate_mappings import states
ROOT=pathlib.Path(__file__).resolve().parents[1]
BASE='https://raw.githubusercontent.com/PrismarineJS/minecraft-data/master/data/pc/1.21.11/'

def state_index(report):
    by_id={}
    by_key={}
    for name,block in report.items():
        for state in block['states']:
            ident=state['id']
            if not isinstance(ident,int) or ident<0 or ident>1_000_000:
                raise ValueError('Invalid state ID')
            key=(name,tuple(sorted((k,str(v)) for k,v in state.get('properties',{}).items())))
            if ident in by_id or key in by_key:
                raise ValueError('Duplicate state ID or properties')
            by_id[ident]=key;by_key[key]=ident
    if not by_id or set(by_id)!=set(range(len(by_id))):
        raise ValueError('State IDs must be contiguous from zero')
    return by_id,by_key

def registry_ids(report,name):
    entries=report[name]['entries']
    result={key:value['protocol_id'] for key,value in entries.items()}
    values=list(result.values())
    if not values or any(not isinstance(v,int) or v<0 for v in values) or set(values)!=set(range(len(values))):
        raise ValueError('Invalid or duplicate registry IDs: '+name)
    return result

def mapping(source,target):
    output=[-1]*len(source)
    for key,ident in source.items():output[ident]=target.get(key,-1)
    return output

def build(directory):
    reports=pathlib.Path(directory)
    blocks=json.loads((reports/'blocks.json').read_text())
    registries=json.loads((reports/'registries.json').read_text())
    _,new_states=state_index(blocks)
    old_blocks=json.load(urllib.request.urlopen(BASE+'blocks.json'))
    old_states={('minecraft:'+name,props):ident for b in old_blocks for ident,(name,props) in states(b)}
    old_items=json.load(urllib.request.urlopen(BASE+'items.json'))
    new_items=registry_ids(registries,'minecraft:item')
    old_items={'minecraft:'+item['name']:item['id'] for item in old_items}
    result={'source':'Mojang 26.3 data generator reports; exact matches only','26.3->1.21.11':{'blocks':mapping(new_states,old_states),'items':mapping(new_items,old_items)},'1.21.11->26.3':{'blocks':mapping(old_states,new_states),'items':mapping(old_items,new_items)}}
    for version,row in result.items():
        if isinstance(row,dict):
            for kind,ids in row.items():print(version,kind,'total',len(ids),'unsupported',ids.count(-1))
    out=ROOT/'assets/mappings-26.3.json';out.write_text(json.dumps(result,separators=(',',':'))+'\n')

if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('reports');args=parser.parse_args();build(args.reports)
