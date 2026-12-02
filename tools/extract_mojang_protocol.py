#!/usr/bin/env python3
"""Extract packet registration order from Mojang's verified, unobfuscated JAR.
Uses javap for build-time inspection only, never executes the server.
Usage: python3 tools/extract_mojang_protocol.py /path/to/server.jar
"""
import hashlib,json,pathlib,re,subprocess,sys,tempfile,zipfile
ROOT=pathlib.Path(__file__).resolve().parents[1]
def extract(path):
    with zipfile.ZipFile(path) as bundle:
        version=json.loads(bundle.read('version.json'))
        names=[n for n in bundle.namelist() if n.startswith('META-INF/versions/') and n.endswith('.jar')]
        assert len(names)==1
        inner=bundle.read(names[0])
    result={'version':version,'jar_sha1':hashlib.sha1(pathlib.Path(path).read_bytes()).hexdigest(),'warning':'IDs only; payload compatibility must be checked separately','states':{}}
    with tempfile.TemporaryDirectory() as temp:
        jar=pathlib.Path(temp)/'server.jar';jar.write_bytes(inner)
        for state,cls in [('play','game.GameProtocols'),('configuration','configuration.ConfigurationProtocols'),('login','login.LoginProtocols')]:
            output=subprocess.check_output(['javap','-classpath',str(jar),'-p','-c','net.minecraft.network.protocol.'+cls],text=True)
            sides={'CLIENTBOUND':[],'SERVERBOUND':[]}
            for line in output.splitlines():
                match=re.search(r'// Field .*PacketTypes\.(CLIENTBOUND|SERVERBOUND)_([A-Z0-9_]+):',line)
                if match:
                    side,name=match.groups()
                    if name not in sides[side]:sides[side].append(name)
            
            for side in sides:
                if 'BUNDLE' in sides[side]:sides[side][sides[side].index('BUNDLE')]='BUNDLE_DELIMITER'
            result['states'][state]={side:{name:i for i,name in enumerate(names)} for side,names in sides.items()}
    out=ROOT/'assets'/('protocol-'+version['id']+'-mojang.json')
    out.write_text(json.dumps(result,indent=2)+'\n');print(out)
if __name__=='__main__':extract(sys.argv[1])
