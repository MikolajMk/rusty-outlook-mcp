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
  const readingPane = '#ReadingPaneContainerId,[data-app-section="ReadingPane"],[data-testid=reading-pane]';
  const documentBody = '[role=document],[data-testid=message-body]';
  const bodyLabel = '[aria-label="Message body" i],[aria-label="Treść wiadomości" i]';
  const bodySelector = documentBody + ',' + bodyLabel;
  const shell = el => visible(el) && !el.closest(
    bodySelector + ',' + readingPane + ',[contenteditable=true],[role=dialog],form');
  const find = selector => [...document.querySelectorAll(selector)].find(shell);
  const search = () => find('#topSearchInput, [role=search] input, input[role=searchbox], ' +
    'input[role=combobox][aria-label*="Search" i], input[role=combobox][aria-label*="Szuk" i]');
  const folders = () => !!find('[role=tree] [role=treeitem], [data-folderid], [data-folder-id]');
  const rowSelector = '[role=option]:is([data-convid],[data-conv-id],[data-conversationid],[data-conversation-id]), ' +
    '[role=option][data-itemid], [role=option][data-item-id], ' +
    '[role=listbox] [data-focusable-row][role=option]';
  const rows = (root = listRoot()) => root ? [...root.querySelectorAll(rowSelector)].filter(el =>
    shell(el) && !el.closest('[role=search],[role=combobox]') &&
    (el.closest('[role=listbox],#MailList') || el.hasAttribute('data-focusable-row'))) : [];
  const capture = items => items.map(row => ({row, key: key(row)}));
  const same = (snapshot, items) => snapshot.length === items.length &&
    items.every((row, i) => row === snapshot[i].row && key(row) === snapshot[i].key);
  // A virtual list can replace every DOM node and still show the old mail.
  // Compare logical identities for transitions and node identity for stability.
  const sameMail = (snapshot, items) => {
    if (snapshot.length !== items.length) return false;
    const keys = new Map();
    for (const {key} of snapshot) keys.set(key, (keys.get(key) || 0) + 1);
    for (const row of items) {
      const id = key(row);
      if (!keys.get(id)) return false;
      keys.set(id, keys.get(id) - 1);
    }
    return true;
  };
  const outsideMail = el => shell(el) && !el.closest('[role=option],[data-testid*=preview i],[data-testid*=snippet i]');
  const emptyResult = (folder = false) => [...(listRoot()?.querySelectorAll(
    '[role=status],h2,h3,[data-testid=no-results],span,#MailList div,[role=listbox] :is(div,p)') || [])]
    .find(el => {
      if (el.childElementCount !== 0 || el.closest('[role=tree]') || !outsideMail(el)) return false;
      const text = el.innerText.trim().replace(/\s+/g,' ');
      return folder
        ? /^(?:this folder (?:is empty|has no (?:messages|items))|nothing (?:in here|in this folder)|it['’]s empty (?:in )?here|(?:there are )?no (?:messages|items)(?: in this folder| to (?:show|display))?|ten folder jest pusty|brak wiadomości(?: w tym folderze)?|w tym folderze nie ma wiadomości)[.!]?$/i.test(text)
        : /^(no results( found)?|no matching messages|we (couldn.t|didn.t) find anything|brak wyników|nie znaleziono wyników)[.!]?$/i.test(text);
    });
  const results = () => /\/(?:mail|owa)\/(?:[^/]+\/)?search(?:\/|$)/i.test(location.pathname) ||
    [...document.querySelectorAll('[role=heading],h1,h2,h3,[role=listbox][aria-label],button[aria-label],[role=button][aria-label]')]
      .some(el => {
        if (!outsideMail(el) || el.closest('[role=tree]')) return false;
        if (el.matches('button,[role=button]'))
          return /^(exit search|close search|zakończ wyszukiwanie|zamknij wyszukiwanie)$/i.test(el.getAttribute('aria-label')?.trim());
        const label = el.matches('[role=listbox]') ? el.getAttribute('aria-label') : el.innerText;
        return /^(?:(?:top |all |search )?results|(?:najlepsze |wszystkie )?wyniki(?: wyszukiwania)?)(?:$|[\s:(])/i.test(label.trim());
      });
  const busy = () => {
    const root = listRoot();
    // A folder branch can keep loading after the mail list is ready.
    // Its busy indicator still blocks operations on that tree.
    const treeOperation = ['folders','folder_info','open_folder','expand_folder'].includes(action);
    return !root || !!root.closest?.('[aria-busy=true]') ||
      [...root.querySelectorAll('[aria-busy=true]')].some(el =>
        shell(el) && (treeOperation || !el.closest('[role=tree]')));
  };
  const controls = selector => [...document.querySelectorAll(selector)].filter(el =>
    outsideMail(el) && !el.closest('[role=listbox],[role=menu],a[href],[role=link]'));
  const selectionWord = /^(?:selected|wybrano|wybran[ay]|zaznaczon[ay])$/i;
  const folderText = el => {
    // Painted text owned by this row only. Never copy titles, account
    // headings, badges, child labels or text from a menu.
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let name = '', last = '';
    for (let node; (node = walker.nextNode()) && name.length <= 256;) {
      const container = node.parentElement;
      if (container.closest('[role=treeitem]') === el && visible(container) &&
          !container.closest('button,a,[role=button],[role=img],[role=menu],[data-testid*=count i]')) {
        const part = node.data.slice(0,257);
        if (part.trim()) last = part;
        name += part;
      }
    }
    // OWA appends a separate accessibility text node to the active row.
    // Concatenation would turn "Inbox" into "Inboxselected" and change
    // the path after every click. Preserve literal names and unselected rows.
    if (folderSelected(el) && selectionWord.test(last.trim())) {
      const prefix = name.slice(0,name.lastIndexOf(last)).trimEnd();
      if (prefix) name = prefix;
    }
    return name.trim().replace(/\s+/g,' ');
  };
  // Remove only complete Outlook counters. A bare count needs a separate
  // painted name so user folders such as "Archive 2025" stay distinct.
  const withoutBadge = name => {
    if (name.length > 256) return name;
    const suffix = /(?:\s*\(\d[\d,. ]{0,15}\)|\n\s*\d+|[,\s•–-]+\d[\d,. ]{0,15}\s+(?:unread(?: (?:items?|messages?|emails?))?|new(?: messages?)?|total(?: items?| messages?)?|(?:items?|messages?|emails?)(?: remaining| unread)?|nieprzeczytan(?:a|e|ych)(?: wiadomoś(?:ć|ci))?))$/i;
    let value = name.replace(/,\s*(?:selected|wybrano)$/i,'').trim();
    for (let i=0;i<2;++i) value = value.replace(suffix,'').trim();
    return value;
  };
  const controlName = el => {
    const painted = el.matches('[role=treeitem]') ? folderText(el) : el.innerText;
    const name = withoutBadge((el.getAttribute('aria-label') || painted || '')
      .replace(/[\u00a0\u202f]/g,' ').trim().toLowerCase());
    if (name.length > 256) return '';
    if (el.matches('[role=treeitem]') && folderSelected(el) && painted) {
      const label = painted.toLowerCase();
      if (name.startsWith(label) && selectionWord.test(name.slice(label.length).trim()))
        return withoutBadge(label);
    }
    const counted = /^(.+?)(?:[,\s•]+\d+|,\s*folder)$/.exec(name);
    if (counted && counted[1] === withoutBadge(painted.trim().toLowerCase())) return counted[1];
    // Alternate accessible counters, e.g. "Inbox, unread: 15". Require
    // a separate exact painted label and a complete counter expression.
    const counter = /^(.+?)[,\s•–-]+(?:unread(?: items?| messages?| emails?)?|items?|messages?|nieprzeczytane)\s*:?\s*\d[\d,. ]{0,15}$/i.exec(name);
    if (counter && counter[1] === withoutBadge(painted.trim().toLowerCase())) return counter[1];
    return name;
  };
  const tabName = el => {
    const name = controlName(el).replace(/[,\s•]+\d+$/,'');
    if (/^(focused|priorytetowe)$/.test(name)) return 'focused';
    if (/^(other|inne)$/.test(name)) return 'other';
    return null;
  };
  // Only an unambiguous Focused/Other pair in the same tab strip can be used.
  const activeTab = el => (el.getAttribute('aria-selected') ?? el.getAttribute('aria-pressed')) === 'true';
  const inboxTabs = () => {
    const strip = '[role=tablist],[role=group],[role=toolbar]';
    const tabs = controls('[role=tablist] [role=tab],:is([role=tablist],[role=group],[role=toolbar]) ' +
      ':is(button,[role=button])[aria-pressed]').filter(tabName);
    if (tabs.length !== 2 || tabName(tabs[0]) === tabName(tabs[1]) ||
        tabs[0].closest(strip) !== tabs[1].closest(strip) ||
        tabs.some(el => el.hasAttribute('aria-pressed') && el.hasAttribute('aria-selected') &&
          el.getAttribute('aria-pressed') !== el.getAttribute('aria-selected'))) return [];
    return tabs;
  };
  // Keep the selected tab's list separate when Outlook leaves two panels
  // mounted during a transition. A dangling association is not a fallback.
  const listRoot = () => {
    const active = inboxTabs().filter(activeTab);
    if (!active.length || results()) return document;
    if (active.length !== 1) return null;
    const id = active[0].getAttribute('aria-controls')?.trim();
    if (!id) return document;
    const panel = document.getElementById(id);
    return shell(panel) && !panel.closest('[role=option]') ? panel : null;
  };
  const builtinName = name => {
    if (['inbox','skrzynka odbiorcza','odebrane'].includes(name)) return 'inbox';
    if (['sent items','sent','elementy wysłane','wysłane'].includes(name)) return 'sent';
    if (['archive','archiwum'].includes(name)) return 'archive';
    return 'unknown';
  };
  const folderName = el => {
    const name = controlName(el);
    const builtin = builtinName(name);
    if (builtin !== 'unknown') return builtin;
    // Some trees paint the unread badge in a sibling without a space.
    // Never strip a year or count from an arbitrary folder name.
    if (el.hasAttribute('aria-label')) return 'unknown';
    const own = [...el.querySelectorAll('span,bdi,div')].filter(n =>
      !n.childElementCount && n.closest('[role=treeitem]') === el && visible(n) &&
      !n.closest('button,a,[role=button],[role=img],[role=menu]') && n.innerText.trim() &&
      !(folderSelected(el) && selectionWord.test(n.innerText.trim())));
    if (own.length !== 2 || !/^\d[\d,. ]{0,15}$/.test(own[1].innerText.trim())) return 'unknown';
    const label = own[0].innerText.trim().toLowerCase();
    return name === label + own[1].innerText.trim() ? builtinName(label) : 'unknown';
  };
  const folderItems = () => controls('[role=tree] [role=treeitem]');
  const folderSelected = el => el.getAttribute('aria-selected') === 'true' ||
    (!el.hasAttribute('aria-selected') && el.matches('[aria-current=true],[aria-current=page]'));
  const selectedFolders = () => folderItems().filter(folderSelected);
  const folderKey = el => {
    const a = el.getAttribute('data-folderid'), b = el.getAttribute('data-folder-id');
    if (a !== null && b !== null && a !== b) return null;
    const value = a ?? b;
    return value?.trim() ? value : null;
  };
  // An unkeyed, selectable row can only be identified by the original node
  // in this isolated world. Do not synthesize identity from a name or index.
  const folderNodes = globalThis.outlookFolderNodes ??= new WeakMap();
  const nodeKey = el => {
    if (!folderNodes.has(el)) folderNodes.set(el, crypto.getRandomValues(new Uint32Array(4)).join('-'));
    return folderNodes.get(el);
  };
  const hasKey = el => el.matches('[data-folderid],[data-folder-id]');
  // Opening a message can update an unread badge. Keep a stable private
  // folder key independent of that counter. For unkeyed controls require
  // both the same node and the same built-in identity or painted path label.
  const folderContext = () => JSON.stringify(selectedFolders().map(el => {
    const key = folderKey(el);
    if (key) return [key];
    const name = folderName(el);
    return [null,nodeKey(el),name === 'unknown' ? folderText(el) : name];
  }));
  const folderRoute = () => {
    const part = location.pathname.match(/^\/(?:mail|owa)\/(?:[^/]+\/)?(inbox|sentitems|archive)(?:\/|$)/i)?.[1]?.toLowerCase();
    return part === 'sentitems' ? 'sent' : part;
  };
  const currentView = () => {
    const search_active = results();
    if (search_active) return { folder:'unknown', tab:'unknown', search_active };
    const route = folderRoute();
    const selected = selectedFolders();
    if (selected.some(el => hasKey(el) && !folderKey(el)))
      return {folder:'unknown',tab:'unknown',search_active};
    if (selected.some(el => folderName(el) === 'unknown')) {
      const custom = !route && selected.length === 1 && (folderKey(selected[0]) ||
        globalThis.outlookSelectedFolder === selected[0]);
      return {folder:custom ? 'custom' : 'unknown',tab:'unknown',search_active};
    }
    const known = new Set(selected.map(folderName).filter(name => name !== 'unknown'));
    if (route) known.add(route);
    const folder = known.size === 1 ? [...known][0] : 'unknown';
    const tabs = folder === 'inbox' ? inboxTabs().filter(activeTab) : [];
    return {folder, tab:tabs.length === 1 ? tabName(tabs[0]) : 'unknown', search_active};
  };
  const observe = () => {
    const root = listRoot();
    const rendered_rows = rows(root).length;
    const list = rendered_rows > 0 || !!root && [...document.querySelectorAll(
      '[role=listbox][aria-label="Message list" i], [role=listbox][aria-label*="Lista wiadomości" i], #MailList'
    )].some(el => root.contains(el) && shell(el));
    const hasSearch = !!search();
    const hasFolders = folders();
    const view = currentView();
    const emptySearch = !list && view.search_active && !busy() && !!emptyResult();
    return {state:(list || emptySearch) && (hasSearch || hasFolders) ? 'mail_list' : 'unconfirmed',
      search:hasSearch, folders:hasFolders, list, rendered_rows, view,
      list_pending:!!(list && !rendered_rows && (busy() || !emptyResult(!view.search_active)))};
  };
  if (action !== 'filter' && action !== 'list') delete globalThis.outlookFilter;
  if (action === 'status') return observe();
  const dropCursor = () => {
    clearTimeout(globalThis.outlookBrowse?.timer);
    delete globalThis.outlookBrowse;
  };
  const dropPositions = () => {
    clearTimeout(globalThis.outlookPositions?.timer);
    delete globalThis.outlookPositions;
  };
  if (!['browse','folders','folder_info'].includes(action)) dropCursor();
  if (['navigate','open_folder'].includes(action)) dropPositions();
  if (observe().state !== 'mail_list' && action !== 'navigate') return fail('mail_not_ready');

  const handles = globalThis.outlookHandles ??= new Map();
  const clearHandles = () => {
    globalThis.outlookGuard?.stop();
    delete globalThis.outlookRevoked;
    handles.clear();
  };
  if (['navigate','open_folder','expand_folder'].includes(action)) globalThis.outlookThread?.stop();
  // Read only painted text. A confirmed body under Full Access can also
  // include the destination of a visible, labelled HTTP(S) anchor. Never
  // click a link, load its target or copy other attributes or HTML.
  const replySeparator = '[id="divRplyFwdMsg" i],[id="x_divRplyFwdMsg" i]';
  const quotes = 'blockquote,.gmail_quote,' + replySeparator;
  const plain = (root, cap, includeLinks = false) => {
    if (!visible(root)) return null;
    const exclude = 'script,style,template,noscript,svg,iframe,object,form,input,button,textarea,select,' +
      '[contenteditable=true],[role=dialog],blockquote,.gmail_quote,[data-testid=preview]';
    const blocks = new WeakSet();
    const anchors = includeLinks ? new WeakMap() : null;
    let node = root, text = '', count = 0;
    const addDestination = anchor => {
      const label = text.slice(anchors.get(anchor)).trim();
      const raw = anchor.getAttribute('href');
      if (!label || !raw || raw.length > 4096 || !/^https?:\/\//i.test(raw) ||
          /[\u0000-\u001f\u007f\\]/.test(raw)) return;
      // Use the literal attribute. A relative address must never acquire
      // Outlook's origin. Rust applies the same filter as for pasted URLs.
      try {
        const url = new URL(raw);
        if (url.href !== label && raw !== label) text += ' (' + url.href + ')';
      } catch { /* malformed destinations are not mail text */ }
    };
    const line = () => { if (text && !text.endsWith('\n')) text += '\n'; };
    while (node && text.length <= cap * 2) {
      if (++count > 16000) return null;
      if (node.nodeType === Node.ELEMENT_NODE) {
        // Outlook's separator precedes the quoted text, which is often
        // spread across the following siblings, even outside its parent.
        if (node.matches(replySeparator)) break;
        const style = getComputedStyle(node);
        if (!node.matches(exclude) && visible(node) && parseFloat(style.fontSize) !== 0 &&
            style.color !== 'rgba(0, 0, 0, 0)' && style.webkitTextFillColor !== 'rgba(0, 0, 0, 0)') {
          if (anchors && node instanceof HTMLAnchorElement && node.hasAttribute('href'))
            anchors.set(node,text.length);
          if (node.tagName === 'BR') text += '\n';
          if (['block','list-item','table-row','table'].includes(style.display)) {
            blocks.add(node);
            line();
          }
          if (style.display === 'table-cell' && text && !/\s$/.test(text)) text += ' ';
          if (node.firstChild) { node = node.firstChild; continue; }
        }
      } else if (node.nodeType === Node.TEXT_NODE) {
        text += node.data.slice(0, cap * 2 + 2);
      }
      while (node) {
        if (anchors?.has(node)) addDestination(node);
        if (blocks.has(node)) line();
        if (node === root) { node = null; break; }
        if (node.nextSibling) { node = node.nextSibling; break; }
        node = node.parentNode;
      }
    }
    return Array.from(text.trim()).slice(0, cap).join('') || null;
  };
  // Keep different Outlook key namespaces separate. A missing key and
  // contradictory aliases must never be treated as the same thing.
  const itemAttrs = ['data-itemid', 'data-item-id'];
  const convAttrs = ['data-convid', 'data-conv-id', 'data-conversationid', 'data-conversation-id'];
  const messageAttrs = ['data-messageid', 'data-message-id'];
  const attrKey = (el, attrs) => {
    let key = null;
    for (const attr of attrs) {
      const value = el.getAttribute(attr);
      if (value === null) continue;
      if (!value.trim() || (key !== null && value !== key)) return false;
      key = value;
    }
    return key;
  };
  const itemKey = el => attrKey(el, itemAttrs);
  const convKey = el => attrKey(el, convAttrs);
  const key = row => {
    const item = itemKey(row), conversation = convKey(row);
    if (item === false || conversation === false) return null;
    return conversation || item ? JSON.stringify([conversation, item]) : null;
  };
  const subjectSelector = '[data-testid=subject], .TtcXM';
  const dateSelector = '[data-testid=date], .qq2gS';
  const recipientSelector = '[data-testid=recipient],[data-testid=recipients],[data-testid=recipient-name],' +
    '[data-testid=to-recipients],[data-testid=message-recipient],[itemprop=recipient] [itemprop=name]';
  const senderSelector = '[data-testid=sender],[data-testid=sender-name],[data-testid=message-sender],[itemprop=sender] [itemprop=name]';
  const addressFields = (row, subject, sent) => {
    const excluded = subjectSelector + ', ' + dateSelector + ', [data-testid*=preview i], ' +
      '[data-testid*=snippet i], [role=button], button, a, [role=img], [role=checkbox], [role=menuitem]';
    const safe = el => shell(el) && !el.closest(excluded) && !el.querySelector(excluded);
    const explicit = selector => [...row.querySelectorAll(selector)].filter(safe);
    const senders = explicit(senderSelector);
    const recipients = sent ? explicit(recipientSelector) : [];
    const fields = {sender:senders.length === 1 ? plain(senders[0],712) : null};
    if (recipients.length === 1) fields.recipient = plain(recipients[0],712);
    if (!subject || senders.length || recipients.length) return fields;
    const candidates = [...row.querySelectorAll('span[title], div[title], bdi[title]')].filter(el =>
      (el.compareDocumentPosition(subject) & Node.DOCUMENT_POSITION_FOLLOWING) &&
      !el.contains(subject) && !el.querySelector('[title]') && safe(el) &&
      !el.closest(recipientSelector) && !el.querySelector(recipientSelector) &&
      [...el.children].every(child => child.matches('span,bdi,b,strong')) && plain(el, 712));
    // The Sent list often has a single painted name without any role.
    // Let clients filter by it without inventing a sender or recipient.
    if (candidates.length === 1) fields[sent ? 'display_name' : 'sender'] = plain(candidates[0],712);
    return fields;
  };
  const dateField = row => {
    const matches = [...row.querySelectorAll(dateSelector + ',[data-testid=message-date],time[datetime]')]
      .filter(el => shell(el) && !el.closest('[data-testid*=preview i],[data-testid*=snippet i],a,button') &&
        !el.querySelector('[data-testid*=preview i],[data-testid*=snippet i]'));
    const leaves = matches.filter(el => !matches.some(other => el !== other && el.contains(other)));
    return leaves.length === 1 ? leaves[0] : null;
  };
  // Only a complete timestamp can cross the boundary. Never return an
  // attribute or infer a year. A short tooltip may hide a complete date.
  const timestamp = el => {
    if (!el) return null;
    for (const raw of [el.getAttribute('datetime'),el.getAttribute('title'),el.innerText,el.getAttribute('aria-label')]) {
      if (!raw || raw.length > 100) continue;
      const parsed = displayTimestamp(raw.trim().replace(/\s+/g,' '));
      if (parsed) return parsed;
    }
    return null;
  };
  const parseTimestamp = raw => {
    if (raw.length > 100) return null;
    const value = raw.trim().replace(/\s+/g,' ');
    const iso = /^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})(?::(\d{2})(\.\d{1,7})?)?(Z|[+-]\d{2}:\d{2})?$/.exec(value);
    const pl = /^(?:[\p{L}.]+,? )?(\d{1,2})\.(\d{1,2})\.(\d{4}),? (\d{1,2}):(\d{2})$/u.exec(value) ||
      /^(?:[\p{L}.]+,? )?(\d{1,2}) (\p{L}+) (\d{4})(?: r\.)?,? (\d{1,2}):(\d{2})$/u.exec(value);
    const us = /^(?:[a-z]+,? )?([a-z]+) (\d{1,2}),? (\d{4})(?: at|,)? (\d{1,2}):(\d{2}) (AM|PM)$/i.exec(value) ||
      (/^en-US$/i.test(document.documentElement.lang) &&
      /^(?:[a-z]+,? )?(\d{1,2})\/(\d{1,2})\/(\d{4}),? (\d{1,2}):(\d{2}) (AM|PM)$/i.exec(value));
    if (!iso && !pl && !us) return null;
    const parts = iso || pl || us;
    const y = +(iso ? parts[1] : parts[3]);
    const month = (us ? parts[1] : parts[2]).toLowerCase();
    const english = ['january','february','march','april','may','june','july','august','september','october','november','december'];
    const polish = ['stycznia','lutego','marca','kwietnia','maja','czerwca','lipca','sierpnia','września','października','listopada','grudnia'];
    const m = +month || (1 + english.findIndex(name => name === month || name.slice(0,3) === month)) ||
      (pl ? 1 + polish.indexOf(month) : 0);
    const d = +(iso ? parts[3] : us ? parts[2] : parts[1]);
    let h = +parts[4];
    const min = +parts[5], sec = +(iso?.[6] || 0);
    if (us) {
      if (h < 1 || h > 12) return null;
      h = h % 12 + (us[6].toUpperCase() === 'PM' ? 12 : 0);
    }
    if (y < 1000 || m < 1 || m > 12 || d < 1 || d > new Date(Date.UTC(y,m,0)).getUTCDate() ||
        h > 23 || min > 59 || sec > 59) return null;
    const local = new Date(Date.UTC(y,m-1,d,h,min,sec)).toISOString().slice(0,19);
    const fraction = (iso?.[7] || '').replace(/0+$/, '').replace(/^\.$/, '');
    if (!iso?.[8]) return local + fraction;
    const zoned = new Date(local + iso[8]);
    return Number.isFinite(zoned.getTime()) ? zoned.toISOString().slice(0,19) + fraction + 'Z' : null;
  };
  const displayTimestamp = value => {
    const known = parseTimestamp(value);
    if (known) return known;
    // A numeric date can be day-first or month-first. Accept only the
    // order established by the locale or by an impossible month number.
    const parts = /^(?:\p{L}{2,12}\.?,? )?(\d{1,2})\/(\d{1,2})\/(\d{4}),? (\d{1,2}):(\d{2})(?: ([AP]M))?$/iu.exec(value);
    if (!parts) return null;
    const [,a,b,year,hour,minute,period] = parts;
    const lang = document.documentElement.lang;
    const monthFirst = +b > 12 || (+a <= 12 && /^en-US$/i.test(lang));
    const dayFirst = +a > 12 || (+b <= 12 && /^(en-(GB|IE|AU|NZ)|pl(-PL)?)$/i.test(lang));
    if (monthFirst === dayFirst) return null;
    const [day, month] = dayFirst ? [a,b] : [b,a];
    let h = +hour;
    if (period) {
      if (h < 1 || h > 12) return null;
      h = h % 12 + (period.toUpperCase() === 'PM' ? 12 : 0);
    }
    return parseTimestamp(day + '.' + month + '.' + year + ' ' + h + ':' + minute);
  };
  const header = (row, view = currentView()) => {
    const subject = row.querySelector(subjectSelector);
    const sent = view.folder === 'sent';
    const date = dateField(row);
    // Never use the complete row or aria-label: they can include a preview.
    return {
      ...addressFields(row,subject,sent),
      subject: plain(subject, 762),
      date: plain(date, 612), date_time: timestamp(date)
    };
  };
  const selected = row => row.getAttribute('aria-selected') === 'true';
  const threadScope = row => JSON.stringify([location.href, folderContext(), currentView(),
    search()?.value, key(row), header(row)]);
  // A fresh row ID is always required. The observer can corroborate the
  // same single body or another header selection for the same group.
  // A matching URL or selected row alone is insufficient.
  const currentThread = () => {
    const thread = globalThis.outlookThread;
    if (!thread) return;
    const list = rows();
    const active = list.filter(selected);
    if (thread.valid() && active.length === 1 && !busy()) {
      const expected = key(active[0]);
      if (expected && list.filter(row => key(row) === expected).length === 1 &&
          thread.scope === threadScope(active[0])) return thread;
    }
    thread.stop('view');
  };
  if (action === 'list' || action === 'filter') currentThread();
  const snapshot = (items, rendered_rows = items.length, sort = true) => {
    clearHandles();
    const dated = items.map(row => ({row, time:timestamp(dateField(row))}));
    const sorted = sort && dated.length > 0 && dated.every(({time}) =>
      time && time.endsWith('Z') === dated[0].time.endsWith('Z'));
    if (sorted) {
      // Remove the shared suffix before comparing variable-length fractions.
      for (const item of dated) item.time = item.time.replace(/Z$/, '');
      dated.sort((a,b) => a.time === b.time ? 0 : a.time > b.time ? -1 : 1);
    }
    const view = currentView();
    const context = folderContext();
    const headers = dated.slice(0, limit).map(({row}, i) => {
      const fields = header(row,view);
      const ref = key(row) && (fields.subject || fields.sender) ? batch + '-' + i : null;
      if (ref) handles.set(ref, {
        row, convid: convKey(row), itemid: itemKey(row),
        path: location.href, context, view, fields, created: performance.now()
      });
      return { id: ref, ...fields };
    });
    return {headers, rendered_rows, matched_rows:items.length, view,
      order:sorted ? 'newest_first' : 'outlook', more_rendered:items.length > limit};
  };
  const wait = async predicate => {
    // The demo search also waits for a compositor frame and viewport
    // observer. They can be delayed on busy, parallel test runners.
    const demoTimeout = action === 'search' ? 2500 : 900;
    const deadline = performance.now() + (demo ? demoTimeout : 8000);
    do {
      const result = predicate();
      if (result) return result;
      await new Promise(resolve => setTimeout(resolve, 75));
    } while (performance.now() < deadline);
    return predicate();
  };
  // These references and private Outlook folder keys live only in this world.
  const folderHandles = globalThis.outlookFolders ??= new Map();
  if (['folders','folder_info','open_folder','expand_folder'].includes(action)) {
    const expander = el => {
      const buttons = [...el.querySelectorAll('button,[role=button]')].filter(button => {
        if (button.closest('[role=treeitem]') !== el || !outsideMail(button) ||
            button.closest('a,form,[role=link],[role=menu],[disabled],[aria-disabled=true],[aria-haspopup]') ||
            button.matches('[form],[formaction],[popovertarget],[aria-expanded=true]') ||
            button.querySelector('a,button,[role=button],[role=link]')) return false;
        const label = button.getAttribute('aria-label')?.trim() || '';
        return /^(expand|expand folder|show subfolders|rozwiń|rozwiń folder|pokaż podfoldery)$/i.test(label) ||
          (!label && button.matches('[data-testid=folder-expander]'));
      });
      return buttons.length === 1 ? buttons[0] : null;
    };
    const tree = () => {
      const shown = new Set(folderItems());
      const recognized = new Set([...shown].filter(el => folderName(el) !== 'unknown')
        .map(el => el.closest('[role=tree]')));
      const entries = [], counts = new Map(), keys = new Map();
      // Compare display-equivalent paths, but revalidate exact names and
      // private keys independently when the handle is used.
      const displayPath = path => JSON.stringify(path.map(name =>
        name.normalize('NFKC').replaceAll('<','‹').replaceAll('>','›').toLowerCase()));
      const rejected = {unrecognized_tree:0, incomplete_path:0, missing_key:0, missing_label:0, unavailable_control:0};
      const structure = {
        visible:shown.size, keyed:0, groups:0, node_bound:0, selected:0,
        recognized_selected:0, route:folderRoute() || 'unknown', inbox_tabs:inboxTabs().length
      };
      for (const el of shown) {
        if (folderKey(el)) structure.keyed++;
        if (folderSelected(el)) {
          structure.selected++;
          if (folderName(el) !== 'unknown') structure.recognized_selected++;
        }
      }
      let collapsed = 0;
      // Preserve holes in flat ARIA trees. Even a hidden or disabled row
      // ends its preceding sibling's branch. It cannot supply an ancestor.
      for (const owner of document.querySelectorAll('[role=tree]')) {
        const stack = [];
        const nodes = [...owner.querySelectorAll('[role=treeitem]')].filter(el =>
          el.closest('[role=tree]') === owner);
        // A mailbox heading can itself be marked aria-selected=false.
        // Distinguish such a heading from a folder that lost its key by
        // requiring a built-in mailbox branch directly underneath it.
        const mailboxRoots = new Set();
        let top;
        for (const el of nodes) {
          const parent = el.parentElement.closest('[role=treeitem]');
          const level = el.getAttribute('aria-level');
          if (!parent && (!level || level === '1')) top = el;
          else if (top && (parent === top || (!parent && level === '2')) &&
              shown.has(el) && folderName(el) !== 'unknown') mailboxRoots.add(top);
        }
        for (const el of nodes) {
          const parent = el.parentElement.closest('[role=treeitem]');
          const explicit = el.getAttribute('aria-level');
          const depth = parent ? stack.findIndex(node => node.el === parent) + 1 : 0;
          const level = explicit === null ? depth + 1 : Number(explicit);
          if (!Number.isInteger(level) || level < 1 || level > 8) {
            stack.length = 0;
            if (shown.has(el)) rejected.incomplete_path++;
            continue;
          }
          if (stack.length >= level) stack.length = level - 1;
          if (!shown.has(el)) continue;
          if (!recognized.has(owner)) { rejected.unrecognized_tree++; continue; }
          const closed = el.getAttribute('aria-expanded') === 'false';
          if (closed) collapsed++;
          if (stack.length !== level - 1 || (parent && (!depth || level !== depth + 1)) ||
              stack.some(node => node.closed)) { rejected.incomplete_path++; continue; }
          const builtin = folderName(el) !== 'unknown';
          const key = folderKey(el);
          if (el.matches('[disabled],[aria-disabled=true]') || el.closest('a,form,[role=button]')) {
            rejected.unavailable_control++; continue;
          }
          const selectable = el.matches('[aria-selected=true],[aria-selected=false],[aria-current=true],[aria-current=page]');
          const expansion = el.matches('[aria-expanded=true],[aria-expanded=false]');
          const group = level === 1 && !builtin && !hasKey(el) && !folderSelected(el) &&
            (expansion ? !selectable || mailboxRoots.has(el) :
              !el.hasAttribute('aria-expanded') && !selectable && mailboxRoots.has(el));
          if (group) {
            // Omit account headings from client-visible paths. Keep the
            // node and its private label in the chain, including after click.
            structure.groups++;
            stack.push({el,key:null,group:true,closed,name:folderText(el),label:el.getAttribute('aria-label')});
            continue;
          }
          if (!key && (hasKey(el) || (!builtin && !(selectable && stack[0]?.group)))) {
            rejected.missing_key++; continue;
          }
          const name = folderText(el);
          if (!name || name.length > 256) { rejected.missing_label++; continue; }
          stack.push({el,key,name,closed});
          if (key) keys.set(key,(keys.get(key) || 0) + 1);
          if (!builtin && !selectable) {
            rejected.unavailable_control++; continue;
          }
          if (!key && !builtin) structure.node_bound++;
          const path = stack.filter(node => !node.group).map(node => node.name);
          const identity = displayPath(path);
          counts.set(identity, (counts.get(identity) || 0) + 1);
          entries.push({el,key,path,identity,chain:stack.slice(),collapsed:closed,selected:folderSelected(el),
            builtin,button:closed ? expander(el) : null});
        }
      }
      const unique = entry => counts.get(entry.identity) === 1 &&
        entry.chain.every(node => !node.key || keys.get(node.key) === 1);
      const unavailable = Object.values(rejected).reduce((sum,n) => sum+n,0);
      return {entries,unique,collapsed,unavailable,rejected,structure};
    };
    const sameDestination = (a,b) => a.key ? a.key === b.key : !b.key && a.el === b.el;
    const samePath = (a,b) => a.identity === b.identity && a.chain.length === b.chain.length &&
      a.chain.every((node,i) => sameDestination(node,b.chain[i]) && node.name === b.chain[i].name &&
        node.group === b.chain[i].group && node.label === b.chain[i].label);
    const info = (entry,ref) => ({folder_id:entry.builtin ? null : ref,expand_id:entry.button ? ref : null,
      path:entry.path,selected:entry.selected,collapsed:entry.collapsed});
    const {entries,unique,collapsed,unavailable,rejected,structure} = tree();
    if (action === 'folders') {
      folderHandles.clear();
      const available = entries.filter(entry => !entry.builtin || entry.button);
      const page = available.slice(request.offset,request.offset+limit).map((entry,i) => {
        if (!unique(entry)) return info(entry,null);
        const ref = batch + '-f' + i;
        folderHandles.set(ref,{...entry,href:location.href,created:performance.now()});
        return info(entry,ref);
      });
      return {entries:page,total:available.length,collapsed,unavailable,rejected,structure};
    }
    const saved = folderHandles.get(id);
    const matches = saved && entries.filter(entry => sameDestination(saved,entry));
    if (!saved || busy() || saved.href !== location.href || performance.now()-saved.created >= 120000 ||
        matches.length !== 1 || !unique(matches[0]) || !samePath(saved,matches[0]) ||
        saved.chain.some((node,i) => node.el !== matches[0].chain[i].el)) return fail('stale_folder');
    if (action === 'folder_info') return info(matches[0],id);
    if (action === 'expand_folder') {
      if (!saved.button || saved.button !== matches[0].button || !saved.collapsed ||
          !matches[0].collapsed) return fail('stale_folder');
      folderHandles.clear();
      clearHandles();
      const scope = () => JSON.stringify([location.href,currentView(),folderContext(),search()?.value]);
      const before = scope();
      saved.button.click();
      let previous;
      const verified = await wait(() => {
        if (scope() !== before) return fail('expansion_unconfirmed');
        const now = tree();
        const opened = now.entries.filter(e => sameDestination(saved,e));
        if (busy() || opened.length !== 1 || !now.unique(opened[0]) || !samePath(saved,opened[0]) ||
            !opened[0].el.matches('[aria-expanded=true]')) {
          previous = null;
          return null;
        }
        const shape = JSON.stringify(now.entries.map(e => [e.path,e.key,e.collapsed]));
        if (shape === previous) return true;
        previous = shape;
        return null;
      });
      return verified || fail('expansion_unconfirmed');
    }
    if (saved.builtin || matches[0].builtin) return fail('stale_folder');
    folderHandles.clear();
    clearHandles();
    globalThis.outlookSearch = undefined;
    const change = !matches[0].selected || results();
    const before = change ? capture(rows()) : null;
    const oldEmpty = emptyResult(true);
    const oldPath = location.pathname;
    if (change) saved.el.click();
    let candidate;
    let issue = 'unstable_list';
    const confirmed = await wait(() => {
      const status = observe();
      const current = rows();
      const selected = selectedFolders();
      const now = tree();
      const destination = now.entries.find(entry => entry.selected && sameDestination(saved,entry));
      const marker = !current.length && emptyResult(true);
      // Selecting a folder and proving that it is empty are separate
      // operations. A changed route and sustained exact selection can
      // confirm navigation alone. Never turn a bare zero into an empty list.
      const waiting = !current.length && !marker && status.list_pending && change &&
        location.pathname !== oldPath && /^\/(?:mail|owa)\/[^/]/i.test(location.pathname);
      if (busy() || status.state !== 'mail_list') issue = 'loading';
      else if (status.view.search_active || folderRoute()) issue = 'route';
      else if (selected.length !== 1) issue = 'selection';
      else if (!destination || selected[0] !== destination.el) issue = 'destination';
      else if (!now.unique(destination)) issue = 'ambiguous';
      else if (!samePath(saved,destination)) issue = 'path';
      else if (current.length && before && sameMail(before,current)) issue = 'unchanged_rows';
      else if (!current.length && !waiting && (!marker || (change && marker === oldEmpty))) issue = 'empty_unconfirmed';
      else issue = null;
      if (issue) {
        candidate = null;
        return null;
      }
      if (candidate && candidate.href === location.href && candidate.marker === marker &&
          same(candidate.rows,current)) {
        if (waiting && performance.now()-candidate.since < 750) return null;
        globalThis.outlookSelectedFolder = destination.el;
        const result = observe();
        return result.view.folder === 'custom' ? result : null;
      }
      candidate = {rows:capture(current),href:location.href,marker,since:performance.now()};
      return null;
    });
    return confirmed || fail({folder_unconfirmed:issue || 'unstable_list'});
  }
  if (action === 'navigate') {
    clearHandles();
    globalThis.outlookSearch = undefined;
    const target = request.target;
    const tab = ['focused','other'].includes(target) ? target : null;
    const folder = tab ? 'inbox' : target;
    if (!['inbox','sent','archive'].includes(folder)) return fail('navigation_unconfirmed');
    // Production has already loaded a fixed Outlook folder URL. Only the
    // offline fixture simulates folder routing with a tree control.
    if (demo) {
      const matches = folderItems().filter(el => folderName(el) === folder);
      if (matches.length !== 1) return fail('navigation_unconfirmed');
      matches[0].click();
    }
    const before = currentView();
    // Bare folder navigation only observes the already requested route.
    // During hydration the selected tree row may briefly disappear or still
    // point to search. Never click a tab until its parent is confirmed.
    if (tab && (before.search_active || before.folder !== folder)) return fail('navigation_unconfirmed');
    let previous;
    // Do not schedule a delayed click after the worker's permission check.
    if (tab && before.tab !== tab) {
      const control = inboxTabs().find(el => tabName(el) === tab);
      if (!control || control.matches('[disabled],[aria-disabled=true]') ||
          control.closest('a,form,[contenteditable=true]')) return fail('navigation_unconfirmed');
      previous = capture(rows());
      control.click();
    }
    let candidate;
    const confirmed = await wait(() => {
      const status = observe();
      const view = status.view;
      if (status.state !== 'mail_list' || busy() || view.search_active || view.folder !== folder ||
          (tab && view.tab !== tab)) {
        candidate = null;
        return null;
      }
      const current = rows();
      // A placeholder list can appear well before Outlook fills its rows.
      if ((previous && sameMail(previous, current)) || (!current.length && !emptyResult(true))) {
        candidate = null;
        return null;
      }
      const context = folderContext();
      if (candidate && candidate.tab === view.tab && candidate.context === context &&
          same(candidate.rows, current)) return status;
      candidate = {rows:capture(current), tab:view.tab, context};
      return null;
    });
    return confirmed || fail('navigation_unconfirmed');
  }
  if (action === 'browse' || action === 'resolve') {
    // A continuation belongs to exactly one verified Outlook view. Consume
    // it before scrolling, including when a redraw fails verification.
    const resolving = action === 'resolve';
    const prior = request.cursor && globalThis.outlookBrowse;
    if (request.cursor && (!prior || prior.cursor !== request.cursor ||
        prior.scope !== request.scope || performance.now() - prior.created >= 120000))
      return fail('stale_cursor');
    dropCursor();
    clearHandles();
    const invalid = () => fail(resolving ? 'stale_reference' : prior ? 'stale_cursor' : 'mail_not_ready');
    const view = currentView();
    const verified = globalThis.outlookSearch ?? currentThread()?.verifiedSearch;
    const context = () => JSON.stringify([location.href,currentView(),folderContext(),search()?.value]);
    const start = context();
    const sameView = () => start === context() && (!view.search_active ||
      (verified && verified.input === search() && verified.query === verified.input.value &&
       verified.context === folderContext() && verified.path === location.href));
    if (busy() || !sameView() || (prior && prior.context !== start)) return invalid();

    // Never scroll the document, a reading pane, a folder tree or a
    // container shared by different lists. Only move one viewport at a time.
    const scroller = root => {
      for (let el = root; el && el !== document.body && el !== document.documentElement; el = el.parentElement) {
        if (!shell(el) || el.querySelector(readingPane + ',[role=tree],'+bodySelector) ||
            el.querySelectorAll('[role=listbox]').length > 1) return null;
        if (/^(auto|scroll|overlay)$/.test(getComputedStyle(el).overflowY) && el.clientHeight > 0) return el;
      }
      return null;
    };
    const sample = () => {
      if (busy() || !sameView()) return null;
      const all = rows();
      if (all.length > 256 || (!all.length && !emptyResult(!view.search_active))) return null;
      const root = all[0]?.closest('[role=listbox],#MailList');
      if (all.some(row => !root || row.closest('[role=listbox],#MailList') !== root)) return null;
      const keys = all.map(key);
      if (keys.some(k => !k || k.length > 8192) || new Set(keys).size !== keys.length) return null;
      const itemIds = all.map(itemKey).filter(Boolean);
      if (new Set(itemIds).size !== itemIds.length) return null;
      const fields = all.map(row => JSON.stringify(header(row, view)));
      let parent = all[0]?.parentElement;
      while (parent && !all.every(row => parent.contains(row))) parent = parent.parentElement;
      const scroll = parent && scroller(parent);
      return {all,keys,fields,scroll,top:scroll?.scrollTop ?? 0};
    };
    const equal = (a,b) => a.top === b.top && a.keys.length === b.keys.length &&
      a.keys.every((k,i) => k === b.keys[i] && a.fields[i] === b.fields[i]);
    let page = sample();
    if (!page || (prior && !equal(prior,page))) return invalid();
    if (view.search_active && (verified.rows.length !== page.keys.length ||
        verified.rows.some((item,i) => item.key !== page.keys[i]))) return invalid();
    const seen = prior?.seen ?? new Set();
    const seenItems = prior?.seenItems ?? new Set();
    const more = p => p.scroll && p.top + p.scroll.clientHeight < p.scroll.scrollHeight - 1;
    let offset = prior?.offset ?? 0;
    // A remembered scroll position is only a hint within the same document
    // and view. Fingerprints below still have to match before issuing any ID.
    let positions = globalThis.outlookPositions;
    if (positions?.scope !== request.scope || positions?.context !== start) {
      dropPositions();
      positions = {scope:request.scope,context:start,values:new Map(),timer:setTimeout(dropPositions,900000)};
      globalThis.outlookPositions = positions;
    }
    const position = resolving && positions.values.get(request.tag);
    if (position && page.scroll && Math.abs(page.top - position.top) > 1) {
      const scroll = page.scroll;
      if (position.top > scroll.scrollHeight - scroll.clientHeight + 1) return invalid();
      scroll.scrollTop = position.top;
      let candidate;
      const restored = await wait(() => {
        if (!sameView()) return {invalid:true};
        const now = sample();
        if (!now || now.scroll !== scroll || Math.abs(now.top - position.top) > 1) {
          candidate = null;
          return null;
        }
        if (candidate && equal(candidate,now) && performance.now()-candidate.since >= 150) return now;
        if (!candidate || !equal(candidate,now)) candidate = {...now,since:performance.now()};
        return null;
      });
      if (!restored || restored.invalid) return invalid();
      page = restored;
    }
    if (prior && offset === page.keys.length) {
      if (!more(page) || !page.keys.length) return invalid();
      const last = page;
      const scroll = last.scroll;
      scroll.scrollTop = last.top + Math.max(1,Math.floor(scroll.clientHeight * 0.6));
      let candidate;
      const advanced = await wait(() => {
        if (!sameView()) return {invalid:true};
        const now = sample();
        if (!now || now.scroll !== scroll || now.top <= last.top || !now.keys.length) {
          candidate = null;
          return null;
        }
        if (candidate && equal(candidate,now) &&
            (now.keys.some(k => !seen.has(k)) || performance.now() - candidate.since >= 450)) return now;
        if (!candidate || !equal(candidate,now)) candidate = {...now,since:performance.now()};
        return null;
      });
      if (!advanced || advanced.invalid) return invalid();
      // Require a contiguous suffix/prefix overlap. A changed header,
      // missing boundary or repeated older key cannot silently skip a row.
      const first = last.keys.indexOf(advanced.keys[0]);
      offset = last.keys.length - first;
      if (first < 0 || offset > advanced.keys.length ||
          last.keys.slice(first).some((k,i) => k !== advanced.keys[i] || last.fields[first+i] !== advanced.fields[i]) ||
          advanced.keys.slice(offset).some(k => seen.has(k)) ||
          advanced.all.slice(offset).some(row => seenItems.has(itemKey(row)))) return invalid();
      page = advanced;
    }

    // Only session-scoped fingerprints cross the private pipe. Match exact
    // bounded header fields as well as both Outlook keys and the source view.
    const source = [location.origin, location.pathname, view, view.search_active ? verified.query : null,
      selectedFolders().map(el => folderKey(el) || (folderName(el) === 'unknown' ? nodeKey(el) : folderName(el)))];
    const fingerprint = async i => {
      const material = JSON.stringify([request.scope,source,page.keys[i],page.fields[i]]);
      if (demo) {
        // about:blank has no Web Crypto digest. Random handles suffice for
        // synthetic rows in this document. Production always requires HTTPS.
        const map = globalThis.outlookDemoRefs ??= new Map();
        if (!map.has(material)) {
          if (map.size >= 512) map.delete(map.keys().next().value);
          map.set(material,crypto.getRandomValues(new Uint32Array(8)));
        }
        return [...map.get(material)].map(n => n.toString(16).padStart(8,'0')).join('');
      }
      const bytes = await crypto.subtle.digest('SHA-256',new TextEncoder().encode(material));
      return [...new Uint8Array(bytes)].map(n => n.toString(16).padStart(2,'0')).join('');
    };
    const end = resolving ? page.keys.length : Math.min(offset + limit,page.keys.length,offset + 512 - seen.size);
    let indices = Array.from({length:end-offset},(_,i) => offset+i);
    const tags = await Promise.all(indices.map(fingerprint));
    // Digesting yields to the page. Revalidate the whole snapshot before
    // assigning a fresh short-lived read handle to a current DOM node.
    const current = sample();
    if (!current || !equal(page,current)) return invalid();
    if (resolving) {
      indices = indices.filter(i => tags[i] === request.tag);
      if (indices.length !== 1) return invalid();
    }
    const selected = indices.map(i => current.all[i]);
    const result = snapshot(selected,current.all.length,false);
    for (const handle of handles.values()) handle.browsed = true;
    const bindings = indices.map((i,n) => ({
      tag:resolving ? request.tag : tags[n],kind:itemKey(current.all[i]) ? 'item' : 'conversation'
    }));
    if (view.search_active) verified.rows = capture(current.all);
    let coverage = 'current_view';
    if (!resolving) {
      clearTimeout(positions.timer);
      positions.timer = setTimeout(dropPositions,900000);
      for (const [n,i] of indices.entries()) {
        seen.add(current.keys[i]);
        const item = itemKey(current.all[i]);
        if (item) seenItems.add(item);
        if (current.scroll) {
          positions.values.delete(tags[n]);
          positions.values.set(tags[n],{top:current.top});
          if (positions.values.size > 200) positions.values.delete(positions.values.keys().next().value);
        }
      }
      if (end < current.keys.length || more(current)) {
        if (seen.size >= 512) coverage = 'scan_limit';
        else {
          coverage = 'more';
          const pending = {cursor:request.next,scope:request.scope,context:start,created:performance.now(),
            keys:current.keys,fields:current.fields,top:current.top,offset:end,seen,seenItems};
          globalThis.outlookBrowse = pending;
          pending.timer = setTimeout(dropCursor,120000);
        }
      } else coverage = current.scroll ? 'scroll_end' : 'rendered_only';
    }
    return {result,bindings,coverage};
  }
  if (action === 'list' || action === 'filter') {
    // Rust applies the same privacy policy as the public header response.
    // Keep an immutable row binding while it filters bounded header pages.
    const pending = globalThis.outlookFilter;
    delete globalThis.outlookFilter;
    clearHandles();
    if (busy()) return fail('mail_not_ready');
    const all = rows();
    if (!all.length && !emptyResult(!results())) return fail('mail_not_ready');
    if (action === 'list' && !request.matches) return snapshot(all);
    const view = currentView();
    const context = JSON.stringify([location.href,view,folderContext()]);
    const start = action === 'filter' && request.offset === 0;
    const saved = start ? {batch,context,rows:capture(all),fields:[]} : pending;
    if (!saved || saved.batch !== batch || saved.context !== context || !same(saved.rows,all))
      return fail('mail_not_ready');
    if (action === 'filter') {
      if (saved.fields.length !== request.offset || all.length > 2048) return fail('mail_not_ready');
      const headers = all.slice(request.offset, request.offset + limit).map(row => header(row,view));
      saved.fields.push(...headers);
      globalThis.outlookFilter = saved;
      return {headers,total:all.length};
    }
    if (saved.fields.length !== all.length || all.some((row,i) =>
        JSON.stringify(header(row,view)) !== JSON.stringify(saved.fields[i]))) return fail('mail_not_ready');
    return snapshot(request.matches.map(i => all[i]), all.length);
  }
  if (action === 'search') {
    folderHandles.clear();
    clearHandles();
    const input = search();
    if (!(input instanceof HTMLInputElement) || !['search','text'].includes(input.type) ||
        input.disabled || input.readOnly) return fail('search_unavailable');
    // A user may have typed unsent text or the previous query may have timed out.
    // Reuse a view only when this isolated world confirmed that exact search.
    const previous = globalThis.outlookSearch ?? currentThread()?.verifiedSearch;
    globalThis.outlookSearch = undefined;
    const initial = rows();
    // Repeated verified searches can survive virtualization. Never apply
    // this shortcut to a different query, a missing key or a changed scope.
    const verifiedRows = () => {
      if (same(previous.rows, initial)) return true;
      const ids = previous.rows.map(row => row.key);
      return ids.length === initial.length && ids.every(Boolean) && new Set(ids).size === ids.length &&
        initial.every((row,i) => key(row) === ids[i]);
    };
    if (input.value === query && previous?.query === query && previous.path === location.href &&
        previous.context === folderContext() && previous.input === input && verifiedRows() && results() && !busy() &&
        (initial.length || emptyResult())) {
      globalThis.outlookSearch = {...previous,rows:capture(initial)};
      return snapshot(initial);
    }
    globalThis.outlookThread?.stop();
    dropPositions();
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
      } else if (!cleared && sameMail(before, current)) {
        candidate = null;
        return null;
      }
      if (candidate && same(candidate, current)) return current;
      candidate = capture(current);
      return null;
    });
    if (!found) return fail('search_unconfirmed');
    globalThis.outlookSearch = {query, input, path: location.href, context:folderContext(), rows: capture(found)};
    return snapshot(found);
  }
  if (action !== 'read' && action !== 'describe') return fail('unsupported');
  const item = handles.get(id);
  const revoked = globalThis.outlookRevoked;
  const expired = reason => fail({snapshot_changed:reason});
  if (!item) return revoked?.ids.has(id) ? expired(revoked.reason) : fail('stale_id');
  const pinned = item.choice?.guard;
  const matchesKey = row => convKey(row) === item.convid && itemKey(row) === item.itemid;
  const matchesHeader = row => JSON.stringify(header(row)) === JSON.stringify(item.fields);
  const invalidation = () => {
    if (performance.now() - item.created >= 120000) return 'expired';
    if (busy()) return 'loading';
    if (item.path !== location.href) return 'route';
    if (item.context !== folderContext() || JSON.stringify(item.view) !== JSON.stringify(currentView())) return 'view';
    if (pinned && !pinned.valid()) return pinned.reason;
    const list = rows();
    // Virtualization may remount a selected search row after the thread
    // has opened. Only a pinned reply has independent, continuously watched
    // pane evidence. Never rebind a list handle or initiate a second click.
    if (pinned && !item.row.isConnected) {
      const replacements = list.filter(matchesKey);
      if (replacements.length !== 1 || !selected(replacements[0]) || !matchesHeader(replacements[0]))
        return 'row';
      item.row = replacements[0];
    }
    if (!list.includes(item.row) || !matchesKey(item.row) || !matchesHeader(item.row)) return 'row';
    if (item.choice && (!selected(item.row) || list.filter(selected).length !== 1)) return 'selection';
    return null;
  };
  const issue = invalidation();
  if (issue) return pinned ? expired(issue) : fail('stale_id');
  if (action === 'describe') return { id, ...(item.choice?.fields || item.fields) };
  // Consume the entire batch, keeping a selected reply under observation
  // until the second stable sample has been read.
  handles.clear();
  folderHandles.clear();
  const previousSearch = globalThis.outlookSearch;
  globalThis.outlookSearch = undefined;
  const opening = !selected(item.row);
  if (opening) globalThis.outlookThread?.stop();
  const resumed = !opening && !item.choice ? currentThread() : undefined;
  const single = resumed?.members.size === 1;
  const knownPanes = globalThis.outlookKnownPanes ??= new WeakMap();
  const refreshRequired = (cause = 'membership') => {
    resumed?.stop(cause);
    return fail({reading_pane_unconfirmed:{conversation_refresh_required:cause}});
  };
  const excluded = '[contenteditable=true],[role=dialog],[role=listbox],[role=option],form,' + quotes;
  const paneRoots = () => [...document.querySelectorAll(readingPane)]
    .filter(el => !el.closest(bodySelector + ',' + excluded) && !el.parentElement?.closest(readingPane));
  const bodies = root => [...root.querySelectorAll(bodySelector)]
    .filter(el => visible(el) && !el.parentElement?.closest(bodySelector) &&
      !el.closest(excluded) && (root !== document || el.matches(documentBody)));

  const articleSelector = 'article,[role=article],[role=listitem]';
  const replyBoundary = [...itemAttrs, ...messageAttrs].map(name => '[' + name + ']').join(',');
  const conversationBoundary = convAttrs.map(name => '[' + name + ']').join(',');
  const replySender = senderSelector;
  const replySubject = subjectSelector + ',[data-testid=message-subject],[itemprop=headline]';
  const replyDate = dateSelector + ',time[datetime],[data-testid=message-date],[itemprop=dateSent]';
  const headerMarkers = replySender + ',' + replySubject + ',' + replyDate;
  // Read only identities on the body boundary or its ancestors in the
  // same pane. A message key is never compared to a list item key.
  const identify = (body, root) => {
    let owner = null, article = null, itemid = null, messageid = null, convid = null;
    for (let el = body; el; el = el.parentElement) {
      const i = itemKey(el), m = attrKey(el, messageAttrs), c = convKey(el);
      if (i === false || m === false || c === false ||
          (i && itemid && itemid !== i) || (m && messageid && messageid !== m) ||
          (c && convid && convid !== c)) return null;
      if (i || m) owner = el;
      itemid ||= i;
      messageid ||= m;
      convid ||= c;
      if (!article && el.matches(articleSelector)) article = el;
      if (el === root) break;
    }
    // A reply key may sit on the body while its header is a sibling. Only
    // use an enclosing article if it owns this one body and no other item.
    if (owner && article && article !== body && article.contains(owner) &&
        bodies(article).length === 1 && [...article.querySelectorAll(replyBoundary)].every(el =>
          el.contains(body) || el.closest(bodySelector))) owner = article;
    return {body, owner, article, itemid, messageid, convid};
  };
  const outsideBody = bodySelector + ',' + excluded + ',[data-testid*=preview i],[data-testid*=snippet i]';
  const fieldsIn = (owner, selector) => [...owner.querySelectorAll(selector)].filter(el => {
    const boundary = el.closest(replyBoundary);
    return visible(el) && (!boundary || boundary === owner || boundary.contains(owner)) &&
      !el.closest(outsideBody) && !el.querySelector(outsideBody + ',' + replyBoundary);
  });
  const replyHeader = ({owner}, lookup = selector => fieldsIn(owner, selector)) => {
    const field = selector => {
      const fields = lookup(selector);
      return fields.length === 1 ? fields[0] : null;
    };
    const sender = plain(field(replySender), 712);
    const subject = plain(field(replySubject), 762);
    const date = field(replyDate);
    if (!sender && !subject) return null;
    return {sender, subject, date:plain(date, 612), date_time:timestamp(date)};
  };
  const conversationRoute = () => {
    const route = location.pathname.match(/\/id\/([^/]+)\/?$/i);
    let routeMatches = false;
    let routeVariant = false;
    if (route && item.convid) {
      try {
        const segment = decodeURIComponent(route[1]);
        const normalize = value => value.replace(/-/g,'+').replace(/_/g,'/').replace(/=+$/,'');
        routeMatches = segment === item.convid;
        routeVariant = !routeMatches && normalize(segment) === normalize(item.convid);
      }
      catch { /* malformed URL segments are not evidence */ }
    }
    return {route, routeMatches, routeVariant};
  };

  const exclusiveOwners = (root, candidates) => {
    // Locate the boundary where two top-level bodies would share a
    // container. Include hidden siblings so collapsed replies cannot be
    // attributed to a different visible message. Ignore nested mail markup.
    const shared = new WeakMap();
    for (const body of root.querySelectorAll(bodySelector)) {
      if (body.parentElement?.closest(bodySelector) || body.closest(excluded)) continue;
      for (let el = body.parentElement; el && el !== root; el = el.parentElement)
        shared.set(el, shared.has(el) ? null : body);
    }
    return candidates.map(({body}) => {
      let owner = null;
      for (let el = body.parentElement; el && shared.get(el) === body; el = el.parentElement)
        owner = el;
      return owner;
    });
  };
  const contactSelector = '[aria-haspopup=dialog],[data-is-focusable=true][role=button]';
  const headingSelector = '[role=heading],h1,h2,h3,h4,h5,h6';

  // Probe relationships only after a refusal. An ID on an arbitrary div,
  // a nearby timestamp or a selected row alone cannot authorize a read.
  const paneLinks = (root, row, candidates, coverage) => {
    const {route, routeMatches, routeVariant} = conversationRoute();
    const uniqueId = el => !!el.id && el.id.length <= 512 &&
      document.getElementById(el.id) === el && document.querySelectorAll('#' + CSS.escape(el.id)).length === 1;
    const refs = (el, attr) => (el.getAttribute(attr) || '').trim().split(/\s+/).filter(Boolean);
    const controlsPane = refs(row,'aria-controls').some(id => {
      const target = document.getElementById(id);
      return target && uniqueId(target) && (target === root || (root.contains(target) &&
        candidates.every(c => target.contains(c.body))));
    });
    const shapes = new Map();
    const times = new Set();
    const owners = exclusiveOwners(root, candidates);
    for (const [index, {body}] of candidates.entries()) {
      const container = owners[index];
      let anchor = false, region = false;
      for (let el = body.parentElement; container?.contains(el); el = el.parentElement) {
        anchor ||= uniqueId(el);
        region ||= el.matches('[role=region],[role=group],section');
      }
      const fields = selector => container ? fieldsIn(container, selector) : [];
      const dates = fields(replyDate + ',time,[title]').filter(el =>
        !el.closest('a,button,[role=button]') && el.childElementCount === 0);
      const labelled = container && refs(body,'aria-labelledby').some(id => {
        const label = document.getElementById(id);
        return label && uniqueId(label) && container.contains(label) &&
          visible(label) && !label.closest(outsideBody) && !label.querySelector(bodySelector);
      });
      const bodyId = uniqueId(body);
      const full = new Set(dates.map(timestamp).filter(Boolean));
      if (full.size === 1) times.add(full.values().next().value);
      shapes.set(body, {
        separate_containers:!!container, unique_body_ids:bodyId, unique_container_ids:anchor,
        labelled_by:!!labelled, regions:region,
        controls_body:bodyId && fields('[aria-controls]').some(el => refs(el,'aria-controls').includes(body.id)),
        headers:fields(headerMarkers + ',header,[role=heading]').length > 0,
        sender_fields:fields(replySender).length > 0,
        date_fields:fields(replyDate + ',time').length > 0,
        complete_dates:full.size > 0,
        time_labels:dates.some(el => /\b\d{1,2}:\d\d\b/.test((el.getAttribute('title') || '').slice(0,100))),
        contact_controls:fields(contactSelector).length > 0,
        disclosure_controls:fields('[aria-expanded]').length > 0
      });
    }
    const links = {
      route_changed:location.href !== item.path, route_item:!!route, route_matches:routeMatches,
      route_variant:routeVariant, distinct_dates:times.size === candidates.length,
      controls_pane:controlsPane,
      list_expander:row.hasAttribute('aria-expanded') || !!row.querySelector(
        '[aria-expanded],[aria-label^="Expand conversation" i],[aria-label^="Rozwiń konwersację" i]')
    };
    for (const name of Object.keys(shapes.get(candidates[0].body)))
      links[name] = coverage(c => shapes.get(c.body)[name]);
    return links;
  };
  // No DOM text, identifiers, element names, counts or attribute values are
  // reported. Derive only fixed, typed signals for the final failed sample.
  const diagnostic = ({cause, pane, candidates, root, row, issues}) => {
    const coverage = predicate => {
      const count = candidates.filter(predicate).length;
      return !count ? 'none' : count === candidates.length ? 'all' : 'partial';
    };
    return {multiple_bodies:{
      cause, pane, row_item:!!item.itemid, row_conversation:!!item.convid,
      links: (cause === 'missing_reply_key' || (cause === 'missing_reply_header' &&
        candidates.every(c => !c.itemid && !c.messageid))) && pane && candidates.length <= 100
        ? {...paneLinks(root, row, candidates, coverage), header_issues:issues} : null,
      item_keys:coverage(c => c.itemid), conversation_keys:coverage(c => c.convid),
      message_keys:coverage(c => c.messageid), articles:coverage(c => c.article),
      labelled_bodies:coverage(c => c.body.matches(bodyLabel + ',[data-testid=message-body]')),
      header_markers:coverage(c => {
        const scope = c.owner || c.article;
        return scope && scope !== c.body && fieldsIn(scope, headerMarkers).length;
      })
    }};
  };

  // Remember node identities only. A failed click can leave the row selected
  // over the previous message, even after the client obtains a fresh list.
  const stale = globalThis.outlookStaleBodies ??= new WeakMap();
  const visitTextNodes = (root, visit) => {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let count = 0, node; (node = walker.nextNode());)
      if (++count > 16000 || !visit(node)) return false;
    return true;
  };
  // A new DOM node can still contain the previous message. If a body was
  // already present, or there is no new click, require a matching Outlook
  // identity. Do not copy previous (unapproved) message text for comparison.
  const priorPane = paneRoots();
  const needsBinding = !opening || (priorPane.length ? priorPane : [document])
    .some(root => bodies(root).length > 0);
  if (opening) {
    for (const old of document.querySelectorAll(bodySelector)) {
      if (old.parentElement?.closest(bodySelector) || old.closest(excluded)) continue;
      const nodes = new WeakSet();
      const captured = visitTextNodes(old, node => nodes.add(node));
      stale.set(old, captured ? nodes : null);
    }
    item.row.click();
  }
  // A URL or a pane key identifies the thread only. For layouts with no
  // reply keys, require a verified open or continuous evidence from one.
  // Never downgrade a partial set of keys or a previously keyed choice.
  const bindUnkeyed = (root, candidates) => {
    if ((!opening && !pinned && !resumed) || !item.convid || item.itemid ||
        candidates.length < 2 || candidates.length > 10 || busy() ||
        candidates.some(c => c.itemid || c.messageid || stale.has(c.body) ||
          !c.body.matches(bodyLabel + ',[data-testid=message-body]'))) return false;
    const {route, routeMatches} = conversationRoute();
    if (route && !routeMatches) return false;
    if (!candidates.every(c => c.convid === item.convid)) {
      // Without a pane key, require an exact transition to the row's
      // conversation. A previous pane could otherwise survive the click.
      if (!routeMatches || candidates.some(c => c.convid) ||
          (opening && (needsBinding || new URL(item.path).pathname === location.pathname))) return false;
    }
    const owners = exclusiveOwners(root, candidates);
    for (const [i, c] of candidates.entries()) {
      const owner = owners[i];
      if (!owner || owner.closest('[aria-busy=true]') ||
          [...owner.querySelectorAll(replyBoundary)].some(el => !el.closest(bodySelector))) return false;
      c.owner = owner;
    }
    return true;
  };

  // A compound header can contain a person's name, a date and action
  // buttons. Do not copy the full header or infer a sender from a control.
  const replyLabel = (heading, contacts, before) => {
    const usable = el => !el.closest('a,[role=link],button,[role=menuitem],[role=img]') &&
      !el.querySelector('a,button,[role=link],input,textarea,[role=menuitem]');
    const labelText = el => {
      if (!usable(el)) return null;
      const text = plain(el, 713);
      return text && text.length <= 712 && !text.includes('\n') ? text : null;
    };
    // A contact needs to be part of the actual heading. Contacts outside
    // it may belong to a recipient list. Never return their names.
    const inside = contacts.filter(el => heading?.contains(el) && el !== heading);
    if (inside.length > 1) return null;
    if (inside.length === 1 && inside[0].matches('[aria-haspopup=dialog]')) {
      const label = labelText(inside[0]);
      if (label) return label;
    }
    if (heading && !heading.querySelector('button,[role=button],[aria-haspopup]')) {
      const label = labelText(heading);
      if (label) return label;
    }
    // A focusable control alone does not establish a name. Only retain a
    // label already present in the approved row, painted in a contact or
    // a heading. Ignore tooltips, inaccessible text and adjacent controls.
    const approved = item.fields.sender;
    if (!approved) return null;
    const matches = before('span,bdi,strong,div').filter(el =>
      !el.childElementCount && (heading?.contains(el) || contacts.some(c => c.contains(el))) &&
      labelText(el) === approved);
    return matches.length === 1 ? approved : null;
  };

  const isDisplayDate = value => {
    const clock = /^(?:(?:\p{L}{2,12}\.?,? )?\d{1,2}[./-]\d{1,2}(?:[./-]\d{4})?,? )?(?:[01]?\d|2[0-3]):[0-5]\d(?: [AP]M)?$/iu;
    return value && value.length <= 100 && (displayTimestamp(value) || clock.test(value));
  };
  const displayDates = before => {
    const times = new Set();
    // Outlook can put the time inside its expandable heading. Accept
    // only a complete date/time-shaped text node, never button captions,
    // a title or a substring of other prose.
    for (const el of before(replyDate + ',time,span,div,bdi,' + headingSelector)) {
      if (el.closest('a,[role=link],button,[role=menuitem],[role=img]') ||
          ![...el.children].every(child => child.matches('svg,[aria-hidden=true i]'))) continue;
      const value = plain(el, 101)?.replace(/\s+/g,' ');
      if (isDisplayDate(value)) times.add(value);
    }
    return [...times];
  };
  // A single reply can have several accessibility headings. Remove only
  // recognized auxiliary fields. Two plausible authors remain ambiguous.
  const recipientHeading = el =>
    el.matches('[itemprop=recipient],[data-testid=recipients],[data-testid=to-recipients],[data-testid=cc-recipients]') ||
    /^(?:to|cc|bcc|do|dw|udw)\s*:/iu.test(plain(el, 24) || '');
  const splitHeading = (all, contacts) => {
    const labels = [];
    const recipients = [];
    for (const el of all) {
      if (recipientHeading(el)) {
        recipients.push(el);
        continue;
      }
      const text = plain(el, 713)?.replace(/\s+/g,' ');
      if (isDisplayDate(text) && !el.querySelector('[aria-haspopup=dialog]')) continue;
      if (!text && el.querySelector('button') && !contacts.some(c => el.contains(c))) continue;
      labels.push(el);
    }
    const inRecipient = el => recipients.some(recipient => recipient.contains(el));
    return {labels, inRecipient};
  };

  const unkeyedHeader = (c, issues = null) => {
    const reject = key => {
      if (issues) issues[key] = true;
      return null;
    };
    const {owner, body} = c;
    const leading = selector => fieldsIn(owner, selector).filter(el =>
      el.compareDocumentPosition(body) & Node.DOCUMENT_POSITION_FOLLOWING);
    const allHeadings = leading(headingSelector);
    const leafHeadings = allHeadings.filter(el => !allHeadings.some(other => other !== el && el.contains(other)));
    const sections = leading('header,[data-testid=message-header],[data-testid=messageHeader]');
    const headers = sections.filter(el => el.matches('header') ||
      !sections.some(other => other.matches('header') && (el.contains(other) || other.contains(el))));
    const {labels, inRecipient} = splitHeading(leafHeadings, leading(contactSelector));
    if (labels.length > 1 || headers.length > 1 ||
        (headers.length && labels.length && !headers[0].contains(labels[0]))) {
      if (issues) {
        issues.multiple_sections ||= headers.length > 1;
        issues.multiple_labels ||= labels.length > 1;
        issues.separate_label ||= headers.length === 1 && labels.some(label => !headers[0].contains(label));
        issues.multiple_contact_labels ||= labels.filter(el => el.matches(contactSelector) ||
          el.querySelector(contactSelector)).length > 1;
      }
      return reject('competing_headers');
    }
    const heading = labels[0];
    const header = headers[0] || heading;
    const before = selector => leading(selector).filter(el => !inRecipient(el));
    const explicit = replyHeader(c, before);
    if (!header) {
      // Some layouts use individually marked fields instead of a header
      // element. Require all three in the same single-message article.
      if (c.article && owner.contains(c.article) && explicit?.sender && explicit.subject &&
          explicit.date_time && before(headerMarkers).every(el => c.article.contains(el))) return explicit;
      return reject('no_leading_header');
    }
    const contacts = before(contactSelector);
    if (!(explicit && c.article && owner.contains(c.article) && c.article.contains(header))) {
      if (!contacts.length) return reject('no_contact_control');
      if (!before('[aria-expanded]').length) return reject('no_disclosure_control');
    }
    const fields = explicit || {sender:null, subject:null, date:null, date_time:null};
    if (!explicit) {
      const label = replyLabel(heading, contacts, before);
      if (label) fields.heading = label;
    }
    if (!fields.date) {
      const times = displayDates(before);
      if (times.length > 1) return reject('competing_dates');
      if (times.length === 1) {
        fields.date = times[0];
        fields.date_time = displayTimestamp(fields.date);
      }
    }
    if (fields.sender || fields.subject || fields.heading || fields.date_time) return fields;
    return reject(fields.date ? 'only_partial_date' : 'no_display_label');
  };

  // Bind to the exact DOM objects. Even a transient replacement followed
  // by restoration of the original text or nodes invalidates a choice.
  const watchPane = (root, replies, fields, threadRow) => {
    let active = true;
    const scope = threadRow && threadScope(threadRow);
    // The longer observer remembers one verified pane, never its text.
    // Issued choices always have their own stricter two-minute observer.
    const lifetime = scope ? 900000 : 120000;
    const stop = reason => {
      if (!active) return;
      active = false;
      guard.reason = reason || 'pane';
      if (guard.record) guard.record.reason = guard.reason;
      observer.disconnect();
      ancestors.disconnect();
      clearTimeout(timer);
      if (scope) {
        globalThis.navigation?.removeEventListener('currententrychange', leave);
        if (globalThis.outlookThread === guard) delete globalThis.outlookThread;
      }
      if (globalThis.outlookGuard === guard) {
        delete globalThis.outlookGuard;
        if (reason && handles.size) globalThis.outlookRevoked = {ids:new Set(handles.keys()),reason};
        handles.clear();
      }
    };
    const openedAt = location.href;
    const leave = () => { if (location.href !== openedAt) stop('route'); };
    const marker = [bodySelector,replyBoundary,conversationBoundary,headerMarkers,headingSelector,
      contactSelector,'[aria-expanded]','time',articleSelector].join(',');
    const decoration = el => el instanceof HTMLButtonElement && !el.matches(marker) &&
      !el.querySelector(marker) && !replies.some(c => el.contains(c.body));
    const changed = records => {
      for (const r of records) {
        if (r.target === threadRow) {
          if (r.target.getAttribute(r.attributeName) !== r.oldValue) return 'selection';
          continue;
        }
        // A body edit, even an edit undone before the next microtask,
        // always retires the whole set. No message text is cached here.
        if (replies.some(c => c.body.contains(r.target))) {
          // A loading or focus annotation still burns all issued IDs.
          // Only a new request can recheck the complete group afterwards.
          if (scope && r.type === 'attributes' &&
              ['data-loaded','data-is-focus-visible','aria-description','aria-describedby','tabindex'].includes(r.attributeName))
            continue;
          // Only a complete, fingerprinted single message can survive a
          // presentation update. Text, links and node changes always revoke.
          if (guard.fingerprint && r.type === 'attributes' &&
              ['class','style','title','width','height'].includes(r.attributeName)) continue;
          return r.type === 'attributes' ? 'body_attribute' : 'body_content';
        }
        if (r.type === 'attributes') {
          if (['aria-description','aria-describedby','tabindex','data-is-focus-visible'].includes(r.attributeName)) continue;
          if (r.attributeName === 'class' && !r.target.matches('.qq2gS,.TtcXM') &&
              !/(^|\s)(qq2gS|TtcXM)(\s|$)/.test(r.oldValue || '')) continue;
          if (r.attributeName === 'title' && r.target.matches('button,[role=button]') &&
              !r.target.matches(marker)) continue;
          return 'pane_attribute';
        }
        if (r.type === 'childList') {
          const nodes = [...r.addedNodes, ...r.removedNodes];
          if (r.target.closest('header,[role=toolbar],[data-testid=message-header]') &&
              nodes.every(decoration)) continue;
          return 'pane_structure';
        }
        return 'header_text';
      }
      return null;
    };
    const observer = new MutationObserver(records => {
      const reason = changed(records);
      if (reason) stop(reason);
    });
    const path = new WeakSet();
    const removed = records => records.some(r => [...r.removedNodes].some(el => path.has(el)));
    const ancestors = new MutationObserver(records => { if (removed(records)) stop('pane'); });
    // A single message has no sibling headers to bind. Protect its body
    // and ancestor chain independently of Outlook's toolbar and controls.
    // Groups still require observation of the complete pane.
    const watched = replies.length === 1 ? replies[0].body : root;
    for (let el = watched; el.parentNode; el = el.parentNode) {
      path.add(el);
      ancestors.observe(el.parentNode, {childList:true});
    }
    const timer = setTimeout(() => stop('expired'), lifetime);
    const members = new Map(replies.map((c, i) => [c.body, {owner:c.owner, fields:fields[i]}]));
    const guard = {root, stop, members, scope, created:performance.now(), valid:() => {
      if (active && performance.now() - guard.created >= lifetime) stop('expired');
      if (active && (!watched.isConnected || removed(ancestors.takeRecords()))) stop('pane');
      const reason = active && changed(observer.takeRecords());
      if (reason) stop(reason);
      return active;
    }};
    observer.observe(watched, {attributes:true, attributeOldValue:true, characterData:true, childList:true, subtree:true});
    if (scope) {
      globalThis.navigation?.addEventListener('currententrychange', leave);
      observer.observe(threadRow, {attributes:true, attributeOldValue:true,
        attributeFilter:['aria-selected', ...convAttrs, ...itemAttrs]});
    }
    return guard;
  };

  const rememberPane = (root, replies, fields, row) => {
    const thread = watchPane(root, replies, fields, row);
    globalThis.outlookThread = thread;
    // Keep only a fixed refusal reason with retired DOM nodes. Never
    // retain the observer (or its fingerprint) through this weak map.
    thread.record = {key:item.convid};
    knownPanes.set(row, thread.record);
    for (const {body} of replies) knownPanes.set(body, thread.record);
    // Preserve a previously confirmed search only across this exact
    // transition. The search operation rechecks the input and rows.
    const before = new URL(item.path);
    const sameResults = item.path === location.href ||
      (conversationRoute().routeMatches && before.search === location.search &&
       before.hash === location.hash &&
       before.pathname.replace(/\/$/,'') === location.pathname.replace(/\/id\/[^/]+\/?$/i,''));
    if (currentView().search_active && sameResults && previousSearch?.path === item.path &&
        previousSearch.context === folderContext() && previousSearch.input === search() &&
        previousSearch.query === previousSearch.input.value)
      thread.verifiedSearch = {...previousSearch, path:location.href};
  };
  const singleKeys = c => [c.itemid, c.messageid, c.convid];

  const settleMs = demo ? 350 : 1000;
  let reason = 'missing_body';
  let sawGroup = false;
  let candidate;
  const pending = cause => {
    candidate?.guard?.stop();
    reason = cause;
    candidate = undefined;
    return null;
  };
  const sample = () => {
    if (resumed && currentThread() !== resumed) return refreshRequired(resumed.reason);
    if (pinned) {
      const issue = invalidation();
      if (issue) return expired(issue);
    }
    // A virtual list may remount the clicked row. Only rebind *after* the
    // authorized click, to a unique row with both original keys and all fields.
    const list = rows();
    const matching = list.filter(matchesKey);
    const row = matching[0];
    if (matching.length !== 1 || (row !== item.row && (!opening || item.row.isConnected)) ||
        !matchesHeader(row)) return pending('row_changed');
    if (!selected(row) || list.filter(selected).length !== 1) return pending('selection_unconfirmed');
    const roots = paneRoots();
    const active = roots.filter(visible);
    if (active.length > 1) return pending({cause:'multiple_panes', pane:true, candidates:[]});
    if (roots.length && !active.length) return pending('missing_body');
    const root = active[0] || document;
    const candidates = bodies(root).map(body => identify(body, root));
    const conflict = (cause, issues) => pending({cause, pane:root !== document, candidates, root, row, issues});
    // A reply disappearing during a re-render does not make the remaining
    // reply the intended one. A known message key can still resolve it.
    if (candidates.length > 1) sawGroup = true;
    if (!candidates.length) return pending('missing_body');
    if (candidates.some(c => !c || (item.convid && c.convid && c.convid !== item.convid)))
      return pending('binding_mismatch');

    const choice = item.choice;
    // Losing the observer cannot turn a changed pane into a direct read,
    // even if siblings disappear or the selected row is remounted.
    if (!opening && !choice && !resumed && !item.itemid && item.convid) {
      const prior = [row, ...candidates.map(c => c.body)].map(node => knownPanes.get(node))
        .find(record => record?.key === item.convid);
      if (prior) return refreshRequired(prior.reason || 'pane');
    }
    const unkeyed = !!pinned || (!choice && !item.itemid && candidates.length > 1 &&
      candidates.every(c => !c.itemid && !c.messageid));
    if (resumed && (root !== resumed.root || resumed.members.size !== candidates.length ||
        (!single && !unkeyed))) return refreshRequired();
    if (unkeyed && !opening && !pinned && !resumed) return refreshRequired('pane');
    if (unkeyed && root === document) return conflict('missing_pane');
    if (pinned && (root !== pinned.root || pinned.members.size !== candidates.length)) return expired('membership');
    if (unkeyed && !bindUnkeyed(root, candidates)) return conflict('missing_reply_key');
    const verified = pinned || resumed;
    if (verified && candidates.some(c => {
      const expected = verified.members.get(c.body);
      return expected?.owner !== c.owner ||
        JSON.stringify(single ? singleKeys(c) : unkeyedHeader(c)) !== JSON.stringify(expected.fields);
    })) return resumed ? refreshRequired('reply_header') : expired('reply_header');
    const wantsItem = !!(choice || item.itemid);
    const matches = candidates.filter(c => {
      if (pinned) return c.owner === choice.owner && c.body === choice.body;
      if (choice) return c.itemid === choice.itemid && c.messageid === choice.messageid;
      return item.itemid && c.itemid === item.itemid;
    });
    if (matches.length > 1) return conflict('duplicate_target');
    if (wantsItem && !matches.length) return pending('binding_mismatch');
    if (!wantsItem && sawGroup && candidates.length === 1) return conflict('group_changed');
    const chosen = matches[0] || (candidates.length === 1 ? candidates[0] : null);
    if ((!chosen || choice) && !unkeyed) {
      // A new ID must prove the same association again, even if a duplicate
      // reply was mounted after the initial list of choices was returned.
      if (root === document) return conflict('missing_pane');
      if (!item.convid) return pending('identity_unconfirmed');
      if (candidates.some(c => !c.itemid && !c.messageid)) return conflict('missing_reply_key');
      if (candidates.some(c => c.convid !== item.convid)) return conflict('missing_conversation_binding');
      if (candidates.some(c => stale.has(c.body))) return conflict('reused_body');
      for (const field of ['itemid', 'messageid']) {
        const ids = candidates.map(c => c[field]).filter(Boolean);
        if (new Set(ids).size !== ids.length) return conflict('duplicate_reply_key');
      }
    }
    if (!chosen) {
      const replies = candidates.slice(0, 10);
      if (replies.some(c => c.body.closest('[aria-busy=true]'))) return pending('busy');
      const issues = unkeyed ? {
        no_leading_header:false, competing_headers:false, no_contact_control:false,
        no_disclosure_control:false, competing_dates:false, only_partial_date:false,
        no_display_label:false, multiple_sections:false, multiple_labels:false,
        separate_label:false, multiple_contact_labels:false
      } : undefined;
      const fields = replies.map(c => unkeyed ? unkeyedHeader(c, issues) : replyHeader(c));
      if (fields.some(h => !h)) return conflict('missing_reply_header', issues);
      const signature = JSON.stringify([location.href, candidates.map(c => [c.itemid, c.messageid, c.convid]), fields]);
      if (candidate?.row === row && candidate.signature === signature &&
          (!unkeyed || (candidate.guard?.root === root && candidate.guard.valid())) &&
          replies.every((c, i) => c.owner === candidate.replies[i].owner && c.body === candidate.replies[i].body)) {
        // Outlook can paint headers first and hydrate buttons and remote
        // content several frames later. Start the lifetime only after a
        // quiet interval. Once issued, a handle can never follow a new body.
        if (unkeyed && performance.now() - candidate.since < settleMs) return null;
        const view = currentView(), context = folderContext(), created = performance.now();
        const guard = candidate.guard;
        if (guard) {
          globalThis.outlookGuard = guard;
          if (opening) rememberPane(root, replies, fields, row);
        }
        const choices = replies.map(({itemid, messageid, owner, body}, i) => {
          const ref = batch + '-' + i;
          handles.set(ref, {...item, row, view, context, path:location.href, created,
            choice:{itemid, messageid, owner, body, guard, fields:fields[i]}});
          return {id:ref, ...fields[i]};
        });
        return {choices, snapshot_bound:!!guard, revalidated:!!resumed,
          more_rendered:candidates.length > choices.length, opened:opening};
      }
      reason = 'unstable_body';
      candidate?.guard?.stop();
      candidate = {row, signature, replies, since:performance.now(),
        guard:unkeyed ? watchPane(root, replies, fields) : null};
      return null;
    }
    const {body, itemid, messageid, convid, owner} = chosen;
    candidate?.guard?.stop();
    if (choice && !pinned && (owner !== choice.owner || body !== choice.body ||
        JSON.stringify(replyHeader(chosen)) !== JSON.stringify(choice.fields)))
      return pending('binding_mismatch');
    const painted = el => visible(el) && !el.closest(quotes);
    if ([...body.querySelectorAll(replyBoundary + ',' + conversationBoundary)].some(el => painted(el) &&
        ((el.matches('[data-itemid],[data-item-id]') && itemKey(el) !== itemid) ||
         (el.matches(conversationBoundary) && convKey(el) !== convid) ||
         (el.matches('[data-messageid],[data-message-id]') && attrKey(el, messageAttrs) !== messageid))))
      return conflict('nested_item');
    const nested = [...body.querySelectorAll(bodySelector)].filter(painted);
    if (nested.length) {
      // An Outlook label can wrap a single role=document. Any independent
      // text, sibling element or second message boundary is ambiguous.
      let child = nested[0];
      if (pinned || nested.length !== 1 || !body.matches(bodyLabel + ',[data-testid=message-body]') ||
          !child.matches('[role=document]') || child.matches(bodyLabel + ',[data-testid=message-body]'))
        return conflict('nested_bodies');
      while (child !== body) {
        if ([...child.parentNode.childNodes].some(n => n !== child &&
            (n.nodeType === Node.ELEMENT_NODE || (n.nodeType === Node.TEXT_NODE && n.data.trim()))))
          return conflict('nested_bodies');
        child = child.parentNode;
      }
    }
    if (body.closest('[aria-busy=true]')) return pending('busy');
    const bound = wantsItem || (!!item.convid && convid === item.convid);
    // Reusing a container is safe only with an explicit identity binding
    // and a replacement of the previous contents. An attribute change alone
    // cannot prove that the old message has finished leaving the pane.
    const previous = stale.get(body);
    if (previous !== undefined && (!bound || !previous || !visitTextNodes(body, node => !previous.has(node))))
      return pending('stale_body');
    if (needsBinding && !bound && !single) return pending('identity_unconfirmed');
    // A shorter second request still needs to verify the complete original
    // selection. Only the newly requested budget can cross the private pipe.
    const budget = single && resumed.fingerprint ? Math.max(max_chars, resumed.budget) : max_chars;
    const text = plain(body, budget + 513, request.include_links === true);
    if (!text) return pending('empty_body');
    if (candidate?.row === row && candidate.body === body && candidate.text === text &&
        candidate.root === root && candidate.path === location.href && candidate.owner === owner &&
        candidate.itemid === itemid && candidate.messageid === messageid && candidate.convid === convid) {
      // A conversation can initially paint only one reply. Give its siblings
      // time to appear before committing to a single unkeyed message.
      if (!bound && !needsBinding && item.convid) {
        if (performance.now() - candidate.since < settleMs) return null;
        const {route, routeMatches} = conversationRoute();
        candidate = undefined;
        if ((!route || routeMatches) && (root !== document || routeMatches))
          rememberPane(root, [chosen], [singleKeys(chosen)], row);
      }
      stale.delete(body);
      const points = Array.from(text);
      const thread = globalThis.outlookThread;
      const result = {text:points.slice(0, max_chars + 512).join(''), truncated:points.length > max_chars + 512,
        opened:opening, scope:'selected_message'};
      if (thread?.members.size === 1 && crypto.subtle &&
          ((single && thread.fingerprint) || (opening && !result.truncated))) {
        // Compare only text from this already verified single body. This
        // internal field is removed before the result leaves Chrome.
        candidate = undefined;
        result.verify = text;
      }
      return result;
    }
    reason = 'unstable_body';
    candidate = {row, body, text, itemid, messageid, convid, owner, root, path:location.href, since:performance.now()};
    return null;
  };
  try {
    const result = await wait(sample);
    if (result?.verify !== undefined) {
      const thread = globalThis.outlookThread;
      const bytes = new TextEncoder().encode(JSON.stringify(result.verify));
      delete result.verify;
      const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
      if (!thread || currentThread() !== thread) return refreshRequired(thread?.reason || 'pane');
      if (single) {
        if (!thread.fingerprint || !digest.every((byte,i) => thread.fingerprint[i] === byte))
          return refreshRequired('body_content');
      } else {
        thread.fingerprint = digest;
        thread.budget = max_chars;
      }
    }
    return result || fail({reading_pane_unconfirmed: typeof reason === 'string' ? reason : diagnostic(reason)});
  } finally {
    pinned?.stop();
    if (candidate?.guard !== globalThis.outlookGuard) candidate?.guard?.stop();
  }
}
