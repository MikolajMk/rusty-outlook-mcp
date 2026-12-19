// Runs in a named, isolated world on the top frame. Arguments are CDP values,
// never JavaScript source. Only the offline demo can inspect fixture mail on about:blank.
async function inspect(request, demo) {
  "use strict";
  const { action, limit, query, id, max_chars, batch } = request;
  const fail = code => ({ code });
  const state = name => action === 'status' ? { state: name } : fail(name);
  if (demo) {
    if (location.href !== 'about:blank' || !document.querySelector('meta[name=outlook-demo]'))
      return fail('outside_outlook');
  } else {
    if (location.protocol === 'chrome-error:') return state('network_error');
    if (['https://login.microsoftonline.com', 'https://login.live.com',
         'https://login.microsoft.com'].includes(location.origin)) return state('sign_in');
    if (!['https://outlook.cloud.microsoft', 'https://outlook.office.com',
          'https://outlook.office365.com'].includes(location.origin)) return state('outside_outlook');
    if (!/^\/(mail|owa)(\/|$)/i.test(location.pathname)) return state('outside_mail');
  }
  const visible = el => el && el.getClientRects().length > 0 &&
    !el.closest('[hidden],[aria-hidden=true],[inert]') && getComputedStyle(el).visibility === 'visible';
  const shell = el => visible(el) && !el.closest(
    '[role=document],[contenteditable=true],[role=dialog],form,[data-testid=message-body]');
  const find = selector => [...document.querySelectorAll(selector)].find(shell);
  const search = () => find('#topSearchInput, [role=search] input, input[role=searchbox], ' +
    'input[role=combobox][aria-label*="Search" i], input[role=combobox][aria-label*="Szuk" i]');
  const folders = !!find('[role=tree] [role=treeitem], [data-folderid], [data-folder-id]');
  const rowSelector = '[role=option][data-convid], [role=option][data-itemid], ' +
    '[role=listbox] [data-focusable-row][role=option]';
  const rows = () => [...document.querySelectorAll(rowSelector)].filter(el =>
    shell(el) && !el.closest('[role=search],[role=combobox]') &&
    (el.closest('[role=listbox],#MailList') || el.hasAttribute('data-focusable-row')));
  const list = rows().length > 0 || !!find('[role=listbox][aria-label="Message list" i], ' +
    '[role=listbox][aria-label*="Lista wiadomości" i], #MailList');
  const ready = list && (!!search() || folders);
  if (action === 'status') return {
    state: ready ? 'mail_list' : 'unconfirmed', search: !!search(), folders, list,
    rendered_rows: rows().length
  };
  if (!ready) return fail('mail_not_ready');

  const handles = globalThis.outlookHandles ??= new Map();
  const trim = (text, cap) => {
    if (!text) return null;
    return Array.from(text.slice(0, cap * 2).trim()).slice(0, cap).join('') || null;
  };
  const key = row => row.dataset.convid || row.dataset.itemid;
  const header = row => {
    const sender = row.querySelector('[data-testid=sender], span[title]:not(.qq2gS):not(.TtcXM)');
    const subject = row.querySelector('[data-testid=subject], .TtcXM');
    const date = row.querySelector('[data-testid=date], .qq2gS[title]');
    // Never use the complete row or aria-label: they can include a preview.
    return {
      sender: visible(sender) ? trim(sender.title || sender.innerText, 200) : null,
      subject: visible(subject) ? trim(subject.innerText, 250) : null,
      date: visible(date) ? trim(date.title || date.innerText, 100) : null
    };
  };
  const snapshot = items => {
    handles.clear();
    const headers = items.slice(0, limit).map((row, i) => {
      const fields = header(row);
      const ref = key(row) && (fields.subject || fields.sender) ? batch + '-' + i : null;
      if (ref) handles.set(ref, { row, key: key(row), path: location.href, fields, created: performance.now() });
      return { id: ref, ...fields };
    });
    return { headers, more_rendered: items.length > limit };
  };
  const wait = async predicate => {
    const deadline = performance.now() + (demo ? 900 : 8000);
    do {
      const result = predicate();
      if (result) return result;
      await new Promise(resolve => setTimeout(resolve, 75));
    } while (performance.now() < deadline);
    return null;
  };
  if (action === 'list') {
    const needle = query?.toLowerCase();
    return snapshot(rows().filter(row => {
      if (!needle) return true;
      const {sender, subject} = header(row);
      return [sender, subject].some(s => s?.toLowerCase().includes(needle));
    }));
  }
  if (action === 'search') {
    handles.clear();
    const input = search();
    if (!(input instanceof HTMLInputElement) || !['search','text'].includes(input.type) ||
        input.disabled || input.readOnly) return fail('search_unavailable');
    const before = rows().map(row => ({row, key: key(row)}));
    // A user may have typed unsent text or the previous query may have timed out.
    // Reuse a view only when this isolated world confirmed that exact search.
    const previous = globalThis.outlookSearch;
    globalThis.outlookSearch = undefined;
    const unchanged = input.value === query && previous?.query === query &&
      previous.path === location.href && previous.input === input &&
      previous.rows.length === before.length &&
      before.every(({row, key}, i) => row === previous.rows[i].row && key === previous.rows[i].key);
    const emptyResult = () => [...document.querySelectorAll('[role=status],h2,h3,[data-testid=no-results],span')]
      .find(el => shell(el) && el.childElementCount === 0 &&
        /^(no results( found)?|we (couldn.t|didn.t) find anything|brak wyników|nie znaleziono wyników)[.!]?$/i.test(el.innerText.trim()));
    const results = () => [...document.querySelectorAll('[role=heading],h1,h2,h3')]
      .some(el => shell(el) && /^(results|search results|wyniki|wyniki wyszukiwania)$/i.test(el.innerText.trim()));
    if (unchanged && results() && !find('[aria-busy=true]')) {
      if (before.length || emptyResult()) {
        globalThis.outlookSearch = previous;
        return snapshot(rows());
      }
    }
    const oldEmpty = emptyResult();
    input.focus();
    if (document.activeElement !== input || !shell(input)) return fail('search_unavailable');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, query);
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await new Promise(resolve => setTimeout(resolve, 100));
    if (!shell(input) || input.value !== query || document.activeElement !== input)
      return fail('search_unavailable');
    // Dispatch to the verified input only. Never type via the OS or arbitrary focused controls.
    for (const type of ['keydown', 'keyup']) input.dispatchEvent(new KeyboardEvent(type, {
      bubbles: true, cancelable: true, key: 'Enter', code: 'Enter', keyCode: 13, which: 13
    }));
    const found = await wait(() => {
      if (!input.isConnected || input.value !== query || !results() || find('[aria-busy=true]')) return null;
      const current = rows();
      if (!current.length) {
        const empty = emptyResult();
        return empty && empty !== oldEmpty ? [] : null;
      }
      if (before.some(old => current.includes(old.row) && key(old.row) === old.key)) return null;
      return current;
    });
    if (!found) return fail('search_unconfirmed');
    globalThis.outlookSearch = {
      query, input, path: location.href, rows: found.map(row => ({row, key: key(row)}))
    };
    return snapshot(found);
  }
  if (action !== 'read') return fail('unsupported');
  const item = handles.get(id);
  const current = () => item && performance.now() - item.created < 120000 &&
    item.path === location.href && rows().includes(item.row) &&
    key(item.row) === item.key && JSON.stringify(header(item.row)) === JSON.stringify(item.fields);
  if (!current()) return fail('stale_id');
  handles.clear();
  globalThis.outlookSearch = undefined;
  const selected = () => item.row.getAttribute('aria-selected') === 'true';
  const bodies = () => [...document.querySelectorAll('[role=document], [data-testid=message-body]')]
    .filter(el => visible(el) && !el.closest('[contenteditable=true],[role=dialog],[role=listbox],form,[role=document] [role=document]'));
  const opening = !selected();
  const oldBodies = bodies();
  if (opening) item.row.click();
  const body = await wait(() => {
    if (!selected() || !item.row.isConnected || !shell(item.row) || key(item.row) !== item.key ||
        rows().some(other => other !== item.row && other.getAttribute('aria-selected') === 'true')) return null;
    const candidates = bodies();
    const last = candidates.at(-1);
    if (!last || (opening && oldBodies.includes(last)) || last.closest('[aria-busy=true]')) return null;
    return last.innerText.trim() ? last : null;
  });
  if (!body) return fail('reading_pane_unconfirmed');
  const text = body.innerText.trim();
  const points = Array.from(text.slice(0, max_chars * 2 + 2));
  return { text: points.slice(0, max_chars).join(''), truncated: points.length > max_chars,
           opened: opening, scope: 'last_visible_message' };
}
