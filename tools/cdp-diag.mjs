// CDP 诊断：连接 WebView2 远程调试端口，收集 console 错误与页面状态
const LIST = async () => (await fetch('http://localhost:9333/json/list')).json();

const diag = async () => {
  const targets = await LIST();
  const page = targets.find(t => t.type === 'page');
  if (!page) { console.log('NO_PAGE', JSON.stringify(targets)); return; }
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  const send = (method, params = {}) => new Promise((res) => {
    const mid = ++id;
    pending.set(mid, res);
    ws.send(JSON.stringify({ id: mid, method, params }));
  });
  const logs = [];
  ws.onmessage = (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); return; }
    if (msg.method === 'Runtime.consoleAPICalled') {
      const text = msg.params.args.map(a => a.value ?? a.description ?? '').join(' ');
      logs.push(`[console.${msg.params.type}] ${text}`);
    }
    if (msg.method === 'Runtime.exceptionThrown') {
      const d = msg.params.exceptionDetails;
      logs.push(`[EXCEPTION] ${d.text} | ${d.exception?.description ?? ''} | ${d.url ?? ''}:${d.lineNumber ?? ''}`);
    }
    if (msg.method === 'Log.entryAdded') {
      const e = msg.params.entry;
      logs.push(`[log.${e.level}] ${e.text} ${e.url ?? ''}`);
    }
    if (msg.method === 'Runtime.executionContextCreated') {
      logs.push('[ctx] created');
    }
  };
  await new Promise(r => ws.onopen = r);
  await send('Runtime.enable');
  await send('Log.enable');
  await send('Page.enable');
  await send('Page.reload');
  await new Promise(r => setTimeout(r, 2500));
  await new Promise(r => setTimeout(r, 4000));
  const state = await send('Runtime.evaluate', { expression: `JSON.stringify({ready: document.readyState, rootChildren: document.getElementById('root')?.children.length ?? -1, rootHtml: (document.getElementById('root')?.innerHTML ?? '').slice(0, 200), bodyText: document.body.innerText.slice(0, 200)})` });
  console.log('=== PAGE STATE ===');
  console.log(state.result?.result?.value ?? JSON.stringify(state));
  console.log('=== CONSOLE LOGS ===');
  console.log(logs.length ? logs.join('\n') : '(no console output)');
  ws.close();
};
diag().catch(e => console.error('DIAG_FAIL', e));
