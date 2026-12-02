const mc=require('minecraft-protocol');
const assert=require('node:assert/strict');
const c=mc.createClient({host:'127.0.0.1',port:25579,username:'ProxyTest',auth:'offline',version:'1.21.11'});
let logins=0, sent=false, answered=false;
const timer=setTimeout(()=>{console.error('timeout',{logins,sent,answered});process.exit(1)},15000);
c.on('error',e=>{console.error(e);process.exit(1)});
c.on('login',()=>{logins++});
c.on('position',p=>{
 c.write('teleport_confirm',{teleportId:p.teleportId});
 if(!sent){sent=true;c.write('chat_command',{command:'connect 127.0.0.1:25580 BackendNick'})}
 else {c.write('chat_command',{command:'omar'})}
});
c.on('player_info',p=>{if(logins>=2 && p.data.some(x=>x.player?.name==='BackendNick')) answered=true});
c.on('show_dialog',p=>{
 if(logins>=2 && JSON.stringify(p).includes('connect $(address) $(nickname)')){
  assert(answered,'Backend should see selected nickname');clearTimeout(timer);c.end();console.log('PASS same connection, reconfiguration, backend nickname, proxy command');setTimeout(()=>process.exit(0),100);
 }
});
