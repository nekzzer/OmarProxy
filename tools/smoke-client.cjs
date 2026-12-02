
const mc = require('minecraft-protocol')
const Chunk = require('prismarine-chunk')('1.21.11')
const assert = require('node:assert/strict')
const c = mc.createClient({host:'127.0.0.1', port:Number(process.env.OMAR_TEST_PORT || 25565), username:'OmarTest', auth:'offline', version:'1.21.11'})
let registries=0, chunks=0, tab=false, board=false, command=false, pong=false, tags=false
const timer=setTimeout(()=>{console.error('timeout',{registries,chunks,tab,board,command,pong});process.exit(1)},15000)
c.on('error',e=>{console.error(e);process.exit(1)})
c.on('packet',(p,m)=>{
  if(m.name==='registry_data') registries++
  if(m.name==='tags') {
    const items=p.tags.find(r=>r.tagType==='minecraft:item')
    assert(items.tags.find(t=>t.tagName==='minecraft:enchantable/head_armor').entries.length > 0)
    const enchantments=p.tags.find(r=>r.tagType==='minecraft:enchantment')
    assert(enchantments.tags.find(t=>t.tagName==='minecraft:exclusive_set/damage').entries.length > 0)
    tags=true
  }
  if(m.name==='map_chunk') {
    assert(tags, 'Tags must arrive before play')
    const chunk=new Chunk(); chunk.load(p.chunkData)
    if(p.x===0 && p.z===0) {
      assert.equal(chunk.getBlockStateId({x:8,y:64,z:8}),13280)
      assert.equal(chunk.getBlockStateId({x:14,y:64,z:8}),14837)
      assert.equal(chunk.getBlockStateId({x:14,y:64,z:14}),12690)
      assert.equal(chunk.getBlockStateId({x:8,y:65,z:8}),0)
    }
    chunks++
  }
  if(m.name==='playerlist_header') tab=true
  if(m.name==='scoreboard_objective') board=true
  if(m.name==='declare_commands') command=true
  if(m.name==='position') {
    c.write('teleport_confirm',{teleportId:p.teleportId})
    c.write('chat_command',{command:'ping'})
  }
  if(m.name==='system_chat' && JSON.stringify(p).includes('Пинг:')) pong=true
  if(registries===23 && chunks===25 && tags && tab && board && command && pong) {
    clearTimeout(timer);console.log('PASS: registries, login, 25 decoded chunks, patterned platform, TAB, sidebar, commands, ping');c.end();
  }
})
