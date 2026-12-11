// 隔离测试：仅模拟窗口事件和内存草稿，不启动应用或访问运行数据。
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const ts = require('typescript');

function load(file, mocks) {
  const source = fs.readFileSync(file, 'utf8');
  const code = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;
  const module = { exports: {} };
  vm.runInNewContext(code, { exports: module.exports, module, require: name => mocks[name] ?? require(name), setTimeout, clearTimeout });
  return module.exports;
}

async function main() {
  const drafts = load('src/features/chat/chatDrafts.ts', {});
  const a = drafts.getChatDraft('a');
  const b = drafts.getChatDraft('b');
  a.text = ' '; b.failedContent = '未发送'; b.failedRequestId = 'failed-1';
  assert.equal(drafts.hasChatExitWork(), true);
  assert.equal(drafts.listChatExitDrafts().length, 2);
  const old = drafts.listChatExitDrafts().find(item => item.petId === 'b');
  b.text = '新内容';
  assert.equal(drafts.discardChatExitDraft(old), false);
  assert.equal(b.failedContent, '未发送');
  b.sending = true;
  assert.equal(drafts.discardChatExitDraft(drafts.listChatExitDrafts().find(item => item.petId === 'b')), false);
  b.sending = false;
  for (const draft of drafts.listChatExitDrafts()) assert.equal(drafts.discardChatExitDraft(draft), true);
  assert.equal(drafts.hasChatExitWork(), false);

  const listeners = new Map();
  const calls = [];
  const timers = [];
  let mounted, unmount, failPrepare = true, canceledListenerRemoved = false, finishCheck;
  const body = { inert: false };
  const vue = { onMounted: fn => { mounted = fn; }, onBeforeUnmount: fn => { unmount = fn; }, nextTick: () => Promise.resolve() };
  const event = { listen: async (name, callback) => {
    if (name === 'prepare-app-exit' && failPrepare) { failPrepare = false; throw Error('injected failure'); }
    listeners.set(name, callback);
    return () => { listeners.delete(name); if (name === 'cancel-app-exit') canceledListenerRemoved = true; };
  } };
  const source = fs.readFileSync('src/composables/safeExit.ts', 'utf8');
  const code = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 } }).outputText;
  const module = { exports: {} };
  const mocks = { vue, '@tauri-apps/api/event': event, '@tauri-apps/api/core': { invoke: async (...args) => { calls.push(args); } }, '../api/runtime': { isTauri: () => true } };
  vm.runInNewContext(code, { exports: module.exports, module, document: { body }, require: name => mocks[name], setTimeout: fn => { timers.push(fn); return 1; }, clearTimeout: () => {} });
  module.exports.useSafeExit(() => new Promise(resolve => { finishCheck = resolve; }), () => {});
  mounted();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(canceledListenerRemoved, true);
  assert.equal(timers.length, 1);
  timers[0]();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(listeners.has('cancel-app-exit'), true);
  assert.equal(listeners.has('prepare-app-exit'), true);
  const preparing = listeners.get('prepare-app-exit')({ payload: { requestId: 'r1' } });
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(body.inert, true);
  listeners.get('cancel-app-exit')({ payload: { requestId: 'r1' } });
  assert.equal(body.inert, true, '保存仍进行时不得解冻');
  finishCheck(true);
  await preparing;
  assert.equal(body.inert, false);
  assert.equal(calls.length, 0, '取消后不得发送迟到的成功应答');
  unmount();
  console.log('隔离验证通过：监听失败重试、取消等待写入、多宠草稿审阅与并发保护');
}
main().catch(error => { console.error(error); process.exitCode = 1; });
