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
    !el.closest('[hidden],[aria-hidden=true i],[inert]') &&
    el.checkVisibility({opacityProperty:true, visibilityProperty:true, contentVisibilityAuto:true});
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
  // Read only painted text nodes. Never copy attributes, HTML, hidden preheaders,
  // form values or common quoted reply blocks. Bound work even for deep mail.
  const plain = (root, cap) => {
    if (!visible(root)) return null;
    const exclude = 'script,style,template,noscript,svg,iframe,object,form,input,button,textarea,select,' +
      '[contenteditable=true],blockquote,#divRplyFwdMsg,.gmail_quote,[data-testid=preview]';
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
    let node = root;
    let text = '';
    let count = 0;
    while (node && text.length <= cap * 2) {
      if (++count > 16000) return null;
      if (node.nodeType === Node.ELEMENT_NODE) {
        const style = getComputedStyle(node);
        if (node.matches(exclude) || !visible(node) || parseFloat(style.fontSize) === 0 ||
            style.color === 'rgba(0, 0, 0, 0)' || style.webkitTextFillColor === 'rgba(0, 0, 0, 0)') {
          while (node && !walker.nextSibling()) node = walker.parentNode();
          node = node && walker.currentNode;
          continue;
        }
        if (node.tagName === 'BR' || ['block','list-item','table-row'].includes(style.display))
          text += '\n';
      } else {
        text += node.data.slice(0, cap * 2 + 2);
      }
      node = walker.nextNode();
    }
    return Array.from(text.trim()).slice(0, cap).join('') || null;
  };
  const key = row => row.dataset.convid || row.dataset.itemid;
  const subjectSelector = '[data-testid=subject], .TtcXM';
  const dateSelector = '[data-testid=date], .qq2gS';
  const senderField = (row, subject) => {
    const excluded = subjectSelector + ', ' + dateSelector + ', [data-testid*=preview i], ' +
      '[data-testid*=snippet i], [role=button], button, a, [role=img], [role=checkbox], [role=menuitem]';
    const safe = el => shell(el) && !el.closest(excluded) && !el.querySelector(excluded);
    const explicit = [...row.querySelectorAll('[data-testid=sender], [data-testid=sender-name]')].find(safe);
    if (explicit) return explicit;
    if (!subject) return null;
    // Outlook nests the display name in the first header line. Only use
    // painted text before the subject. Titles may contain a private address.
    const candidates = [...row.querySelectorAll('span[title], div[title]')].filter(el =>
      (el.compareDocumentPosition(subject) & Node.DOCUMENT_POSITION_FOLLOWING) &&
      !el.contains(subject) && !el.querySelector('[title]') && safe(el) &&
      [...el.children].every(child => child.matches('span,bdi,b,strong')) && plain(el, 712));
    return candidates.length === 1 ? candidates[0] : null;
  };
  const header = row => {
    const subject = row.querySelector(subjectSelector);
    const sender = senderField(row, subject);
    const date = row.querySelector('[data-testid=date], .qq2gS[title]');
    // Never use the complete row or aria-label: they can include a preview.
    return {
      sender: plain(sender, 712),
      subject: plain(subject, 762),
      date: plain(date, 612)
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
    return predicate();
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
    const capture = items => items.map(row => ({row, key: key(row)}));
    const same = (snapshot, items) => snapshot.length === items.length &&
      items.every((row, i) => row === snapshot[i].row && key(row) === snapshot[i].key);
    const outsideMail = el => shell(el) && !el.closest('[role=option],[role=document],[data-testid=preview]');
    const emptyResult = () => [...document.querySelectorAll('[role=status],h2,h3,[data-testid=no-results],span')]
      .find(el => el.childElementCount === 0 && outsideMail(el) &&
        /^(no results( found)?|we (couldn.t|didn.t) find anything|brak wyników|nie znaleziono wyników)[.!]?$/i.test(el.innerText.trim()));
    const results = () => /\/(?:mail|owa)\/(?:[^/]+\/)?search(?:\/|$)/i.test(location.pathname) ||
      [...document.querySelectorAll('[role=heading],h1,h2,h3,[role=listbox][aria-label],button[aria-label],[role=button][aria-label]')]
        .some(el => {
          if (!outsideMail(el)) return false;
          if (el.matches('button,[role=button]'))
            return /^(exit search|close search|zakończ wyszukiwanie|zamknij wyszukiwanie)$/i.test(el.getAttribute('aria-label')?.trim());
          const label = el.matches('[role=listbox]') ? el.getAttribute('aria-label') : el.innerText;
          return /^(?:(?:top |all |search )?results|(?:najlepsze |wszystkie )?wyniki(?: wyszukiwania)?)(?:$|[\s:(])/i.test(label.trim());
        });
    const busy = () => !!find('[aria-busy=true]');
    // A user may have typed unsent text or the previous query may have timed out.
    // Reuse a view only when this isolated world confirmed that exact search.
    const previous = globalThis.outlookSearch;
    globalThis.outlookSearch = undefined;
    const initial = rows();
    if (input.value === query && previous?.query === query && previous.path === location.href &&
        previous.input === input && same(previous.rows, initial) && results() && !busy() &&
        (initial.length || emptyResult())) {
      globalThis.outlookSearch = previous;
      return snapshot(initial);
    }
    input.focus();
    if (document.activeElement !== input || !shell(input)) return fail('search_unavailable');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, query);
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await new Promise(resolve => setTimeout(resolve, 100));
    if (!shell(input) || input.value !== query || document.activeElement !== input)
      return fail('search_unavailable');
    const before = capture(rows());
    const oldEmpty = emptyResult();
    // Dispatch to the verified input only. Never type via the OS or arbitrary focused controls.
    for (const type of ['keydown', 'keyup']) input.dispatchEvent(new KeyboardEvent(type, {
      bubbles: true, cancelable: true, key: 'Enter', code: 'Enter', keyCode: 13, which: 13
    }));
    // Virtualized results can reuse any subset of inbox nodes. Require
    // evidence of a post-submit change and a stable, non-busy result view.
    let candidate = null;
    let cleared = false;
    const found = await wait(() => {
      const current = rows();
      if (before.length && !current.length) cleared = true;
      if (!input.isConnected || input.value !== query || busy() || !results()) {
        candidate = null;
        return null;
      }
      if (!current.length) {
        const empty = emptyResult();
        if (!empty || empty === oldEmpty) { candidate = null; return null; }
      } else if (!cleared && same(before, current)) {
        candidate = null;
        return null;
      }
      if (candidate && same(candidate, current)) return current;
      candidate = capture(current);
      return null;
    });
    if (!found) return fail('search_unconfirmed');
    globalThis.outlookSearch = {query, input, path: location.href, rows: capture(found)};
    return snapshot(found);
  }
  if (action !== 'read' && action !== 'describe') return fail('unsupported');
  const item = handles.get(id);
  const current = () => item && performance.now() - item.created < 120000 &&
    item.path === location.href && rows().includes(item.row) &&
    key(item.row) === item.key && JSON.stringify(header(item.row)) === JSON.stringify(item.fields);
  if (!current()) return fail('stale_id');
  if (action === 'describe') return { id, ...item.fields };
  handles.clear();
  globalThis.outlookSearch = undefined;
  const selected = () => item.row.getAttribute('aria-selected') === 'true';
  const pane = '[role=document], [data-testid=message-body]';
  const bodies = () => [...document.querySelectorAll(pane)]
    .filter(el => visible(el) && !el.parentElement?.closest(pane) &&
      !el.closest('[contenteditable=true],[role=dialog],[role=listbox],form'));
  const opening = !selected();
  const oldBodies = bodies();
  if (opening) item.row.click();
  const body = await wait(() => {
    if (!selected() || !item.row.isConnected || !shell(item.row) || key(item.row) !== item.key ||
        JSON.stringify(header(item.row)) !== JSON.stringify(item.fields) ||
        rows().some(other => other !== item.row && other.getAttribute('aria-selected') === 'true')) return null;
    const candidates = bodies();
    if (candidates.length !== 1) return null;
    const last = candidates[0];
    const owner = item.row.dataset.convid ? 'data-convid' : 'data-itemid';
    const binding = last.closest('[' + owner + ']');
    if (binding && binding.getAttribute(owner) !== item.key) return null;
    if (!last || (opening && oldBodies.includes(last)) || last.closest('[aria-busy=true]')) return null;
    return plain(last, max_chars + 513);
  });
  if (!body) return fail('reading_pane_unconfirmed');
  const points = Array.from(body);
  return { text: points.slice(0, max_chars + 512).join(''), truncated: points.length > max_chars + 512,
           opened: opening, scope: 'last_visible_message' };
}
