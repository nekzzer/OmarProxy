const mc = require('minecraft-protocol')
const assert = require('node:assert/strict')
const clients = []
let added=false, removed=false, moved=false
const timeout=setTimeout(()=>{console.error({added,removed,moved});process.exit(1)},12000)
function make(name) {
 const c=mc.createClient({host:'127.0.0.1',port:25579,username:name,auth:'offline',version:'1.21.11'})
 clients.push(c);c.on('error',e=>{throw e});return c
}
const a=make('WalkerA')
a.on('player_info',p=>{if(p.data.some(x=>x.player?.name==='WalkerB')) {added=true;b.end()}})
a.on('player_remove',()=>{removed=true;finish()})
let b
let positions=0
a.on('position',p=>{
 positions++;a.write('teleport_confirm',{teleportId:p.teleportId})
 if(positions===1) {
  a.write('position',{x:24,y:65,z:8.5,flags:{onGround:true,hasHorizontalCollision:false}})
  b=make('WalkerB')
  setTimeout(()=>{assert.equal(positions,1,'Valid walking must not cause teleport');moved=true;finish()},1500)
 }
})
function finish(){if(added&&removed&&moved){clearTimeout(timeout);clients.forEach(c=>c.end());console.log('PASS: join/leave TAB updates and movement beyond old platform boundary')}}
