(includeHeaders => {
  const origin = location.origin;
  if (['https://login.microsoftonline.com', 'https://login.live.com',
       'https://login.microsoft.com'].includes(origin)) return {state: 'sign_in'};
  if (location.protocol === 'chrome-error:') return {state:'network_error'};
  if (!['https://outlook.cloud.microsoft', 'https://outlook.office.com',
        'https://outlook.office365.com'].includes(origin)) return {state:'outside_outlook'};
  if (!/^\/(mail|owa)(\/|$)/i.test(location.pathname)) return {state:'outside_mail'};

  // Inspect the mailbox shell only. Nothing from the reading pane or login form.
  const visible = el => el.getClientRects().length && !el.closest('[hidden],[aria-hidden=true]');
  const any = selector => [...document.querySelectorAll(selector)].some(visible);
  const search = any('#topSearchInput, [role=search] input, input[role=searchbox], input[role=combobox][aria-label*="Search" i], input[role=combobox][aria-label*="Szuk" i]');
  const folders = any('[role=tree] [role=treeitem], [data-folderid], [data-folder-id]');
  const rows = [...document.querySelectorAll('[role=option][data-convid], [role=option][data-itemid], [role=listbox] [data-focusable-row][role=option]')].filter(visible);
  const list = rows.length > 0 || any('[role=listbox][aria-label="Message list" i], [role=listbox][aria-label*="Lista wiadomości" i], #MailList');
  const ready = list && (search || folders);
  if (includeHeaders && ready) {
    // No fallback to full row text or aria-label: both may contain the message preview.
    const headers = rows.slice(0, 10).map(row => {
      const sender = row.querySelector('[data-testid="sender"], span[title]:not(.qq2gS)');
      const subject = row.querySelector('[data-testid="subject"], .TtcXM');
      return {
        sender: sender?.getAttribute('title')?.trim().slice(0, 200) || null,
        subject: subject?.innerText?.trim().slice(0, 250) || null
      };
    });
    return {headers};
  }
  return {state: ready ? 'mail_list' : 'unconfirmed', search, folders, list, rendered_rows: rows.length};
})
