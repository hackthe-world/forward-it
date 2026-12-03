const form = document.querySelector('#add');
const rules = document.querySelector('#rules');
const empty = document.querySelector('#empty');
const message = document.querySelector('#message');
let rendered = '';

async function request(path, options = {}) {
  const res = await fetch(path, {
    ...options,
    headers: { 'X-Forward-It': '1', ...options.headers },
  });
  if (!res.ok) {
    const error = await res.json().catch(() => ({}));
    throw new Error(error.error || `Request failed (HTTP ${res.status})`);
  }
  return res.json();
}

function element(tag, text, className) {
  const node = document.createElement(tag);
  node.textContent = text;
  if (className) node.className = className;
  return node;
}

function button(label, action) {
  const node = element('button', label);
  node.type = 'button';
  node.addEventListener('click', async () => {
    node.disabled = true;
    message.textContent = '';
    try {
      await action();
    } catch (error) {
      message.textContent = error.message;
    } finally {
      node.disabled = false;
    }
  });
  return node;
}

function ruleRow(rule) {
  const row = element('div', '', 'rule');
  const title = element('div', '');
  title.append(element('strong', rule.name), element('small', rule.type.toUpperCase()));

  const target = rule.localIP.includes(':') ? `[${rule.localIP}]` : rule.localIP;
  const local = element('div', `${target}:${rule.localPort}`);
  local.append(element('small', 'Target'));

  const publicAddress = element('div', '');
  const status = rule.status === 'running' ? 'Listening' : rule.status;
  publicAddress.append(element('code', rule.endpoint), element('small', rule.error || status));

  const actions = element('div', '', 'actions');
  actions.append(
    button('Copy', async () => {
      await navigator.clipboard.writeText(rule.endpoint);
      message.textContent = 'Public endpoint copied.';
    }),
    button('Remove', async () => {
      await request(`/api/forwards/${encodeURIComponent(rule.name)}`, { method: 'DELETE' });
      await refresh();
    }),
  );
  row.append(title, local, publicAddress, actions);
  return row;
}

async function refresh() {
  const data = await request('/api/status');
  const current = JSON.stringify(data);
  if (current === rendered) return;
  rendered = current;
  document.querySelector('#relay').textContent = data.relay;
  document.querySelector('#pending').hidden = !data.pending;
  empty.textContent = 'No services are forwarded.';
  empty.hidden = data.rules.length > 0;
  rules.replaceChildren(...data.rules.map(ruleRow));
  form.elements.public.min = data.ports.start;
  form.elements.public.max = data.ports.end;
  form.elements.public.placeholder = data.ports.start === data.ports.end
    ? data.ports.start
    : `${data.ports.start}–${data.ports.end}`;
}

form.addEventListener('submit', async event => {
  event.preventDefault();
  const submit = form.querySelector('button');
  submit.disabled = true;
  message.textContent = '';
  const fields = new FormData(form);
  try {
    await request('/api/forwards', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        name: fields.get('name'),
        type: fields.get('protocol'),
        localIP: fields.get('ip'),
        localPort: Number(fields.get('local')),
        remotePort: Number(fields.get('public')),
      }),
    });
    form.reset();
    await refresh();
  } catch (error) {
    message.textContent = error.message;
  } finally {
    submit.disabled = false;
  }
});

async function poll() {
  try {
    await refresh();
  } catch {
    rendered = '';
    rules.replaceChildren();
    empty.hidden = false;
    empty.textContent = 'Cannot read forward status. Check that the local agent is running.';
  } finally {
    setTimeout(poll, 2500);
  }
}

poll();
