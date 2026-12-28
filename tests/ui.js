// Runs only in debug builds when LINKSHARE_QA points to an isolated test folder.
(async function () {
  const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const q = (s) => document.querySelector(s);
  let reports = Promise.resolve();
  function report(message) {
    reports = reports.then(() => window.__TAURI__.core.invoke('link_command', { op: 'qa', data: message }));
  }
  window.addEventListener('error', (e) => report('ERROR ' + e.message + ' ' + e.lineno));
  report('init');
  window.addEventListener('unhandledrejection', (e) => report('ERROR ' + e.reason));
  const wait = async (fn) => {
    for (let i = 0; i < 360; i++) {
      if (fn()) return;
      await delay(70);
    }
    throw Error('timeout ' + fn);
  };
  const expect = (value, msg) => {
    if (!value) throw Error(msg);
    report('PASS ' + msg);
  };
  const click = (s) => {
    if (!q(s)) throw Error('missing ' + s);
    q(s).click();
  };
  const shot = async (name) => {
    await delay(name === 'overview' ? 1050 : 450);
    const box = q('#overlay [role=dialog]')?.getBoundingClientRect();
    if (box && name !== 'commands')
      expect(
        Math.abs((box.left + box.right) / 2 - innerWidth / 2) < 2 &&
          Math.abs((box.top + box.bottom) / 2 - innerHeight / 2) < 2 &&
          box.height < innerHeight - 20,
        name + ' is centered',
      );
    expect(q('#rail').getBoundingClientRect().width >= 50, 'navigation icons available');
    report('SCREEN ' + name + ' ' + innerWidth + 'x' + innerHeight);
    await delay(1350);
  };
  const ready = () => !document.body.hasAttribute('aria-busy');
  try {
    await wait(() => q('[data-go="start"]') && ready());
    expect(document.body.innerText.includes('172.') && q('#traffic'), 'gateway parameters and chart');
    await document.fonts.ready;
    for (const family of ['Link Inter', 'Link SC']) {
      const faces = await document.fonts.load('500 14px "' + family + '"', 'LinkShare 网络共享');
      expect(
        faces.some((face) => face.status === 'loaded'),
        family + ' font loaded',
      );
    }
    expect(getComputedStyle(q('.data .value')).fontVariantNumeric.includes('tabular-nums'), 'align IP digits');
    const rail = q('#rail');
    const width = () => Math.round(rail.getBoundingClientRect().width);
    const mainLeft = () => q('main').getBoundingClientRect().left;
    const move = (type) => rail.dispatchEvent(new PointerEvent(type, { pointerType: 'mouse' }));
    expect(!q('.brand,.logo') && !rail.innerText.includes('LinkShare'), 'no brand in sidebar');
    expect(!q('#rail button[title], #rail button:not([aria-label])'), 'rail labels without duplicate tooltips');
    expect(width() >= 50 && width() <= 72, 'icons at rest');
    const startX = mainLeft();
    await shot('overview');
    click('[data-go="theme"]');
    await wait(() => ready() && document.documentElement.dataset.theme === 'dark');
    await shot('night');
    click('[data-go="theme"]');
    await wait(() => ready() && document.documentElement.dataset.theme === 'light');
    move('pointerenter');
    expect(rail.classList.contains('expanded'), 'hover begins immediately');
    await delay(400);
    expect(width() >= 180 && mainLeft() === startX, 'hover without reflow');
    await shot('hover');
    move('pointerleave');
    expect(!rail.classList.contains('expanded'), 'collapse begins immediately');
    await delay(450);
    expect(width() <= 72, 'leave collapses');
    click('[data-go="sidebar"]');
    await wait(() => ready() && width() >= 180 && mainLeft() > 160);
    await delay(360);
    expect(document.body.classList.contains('pinned'), 'pin');
    move('pointerleave');
    await delay(420);
    expect(width() >= 180, 'pin persists on leave');
    await shot('pinned');
    click('[data-go="sidebar"]');
    await wait(() => ready() && width() <= 72);
    await delay(300);
    expect(mainLeft() === startX, 'unpin');
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    rail.querySelector('[data-go="commands"]').focus();
    await delay(350);
    expect(width() >= 180, 'keyboard focus expands');
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    q('[data-go="theme"]').focus();
    await delay(380);
    expect(width() <= 72, 'keyboard focus leaves');

    click('[data-go="site"]');
    expect(
      q('#sites') &&
        q('#sites').innerText.includes('Nintendo eShop') &&
        q('#sites').innerText.includes('Steam 商店'),
      'presets from Rust',
    );
    await shot('sites');
    const search = (value) => {
      q('#siteSearch').value = value;
      q('#siteSearch').dispatchEvent(new Event('input'));
    };
    search('eshop');
    expect(document.querySelectorAll('#sites .site-entry').length === 1, 'search by display name');
    search('www.nintendo.com/us/store/games/');
    click('#sites [data-go="addSite"]');
    expect(q('#f-url').value === 'www.nintendo.com/us/store/games/', 'carry address from search into editor');
    q('#f-label').value = 'Nintendo Store · 美国';
    await shot('addsite');
    q('#f-url').value = 'localhost';
    q('#siteForm').requestSubmit();
    await wait(() => ready() && q('#siteForm .form-error')?.innerText);
    expect(!!q('#siteForm'), 'invalid site stays in form');
    q('#f-url').value = 'www.nintendo.com/us/store/games/';
    q('#siteForm').requestSubmit();
    await wait(() => ready() && !q('#siteForm'));
    expect(
      q('[data-go="check"]').title.includes('Nintendo Store · 美国') && !q('[data-report]'),
      'save selects without a request',
    );
    click('[data-go="site"]');
    expect(q('.custom .site-choice').getAttribute('aria-current') === 'true', 'saved site selected');
    await delay(2350);
    await shot('mysites');
    click('[data-go^="editSite:"]');
    q('#f-label').value = '任天堂美区';
    q('#siteForm').requestSubmit();
    await wait(() => ready() && !q('#siteForm'));
    click('[data-go="site"]');
    expect(q('.custom .site-title').innerText === '任天堂美区', 'edit saved site');
    click('[data-go^="removeSite:"]');
    click('[data-go^="deleteSite:"]');
    await wait(() => ready() && q('#sites') && !q('.custom .site-choice'));
    expect(q('.current .site-choice').title.includes('www.apple.com'), 'remove and restore default');
    search('ec.nintendo.com');
    q('#siteSearch').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await wait(() => q('[data-report]'));
    expect(
      q('[data-report]').innerText.includes('eShop') &&
        q('[data-report] .result-body').title.includes('ec.nintendo.com/HK/'),
      'select eShop checks the configured URL',
    );
    await shot('eshop');
    click('[data-go="site"]');
    search('www.apple.com');
    click('#sites .site-choice');
    await wait(() => ready() && q('[data-report] .result-body')?.title.includes('www.apple.com'));

    click('[data-go="commands"]');
    expect(q('#palette input'), 'command menu');
    await shot('commands');
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    click('[data-go="new"]');
    await shot('profile');
    const form = q('#edit');
    const dt = new DataTransfer();
    dt.setData('text/plain', 'socks5://127.0.0.1:10080');
    q('#f-host').dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, cancelable: true }));
    expect(q('#f-port').value === '10080' && q('#f-host').value === '127.0.0.1', 'paste proxy URL');
    for (let [key, value] of Object.entries({ name: 'QA · Custom', host: '127.0.0.1', port: 7890 }))
      form.elements.namedItem(key).value = value;
    form.requestSubmit();
    await wait(() => !q('#edit') && ready());
    expect(document.body.innerText.includes('QA · Custom'), 'create and select');
    click('[data-go="check"]');
    await wait(() => q('[data-report]'));
    await shot('checked');
    click('[data-go="nav:checks"]');
    expect(document.body.innerText.includes('www.apple.com'), 'diagnostic history');
    expect(q('.check-history').innerText.includes('ec.nintendo.com'), 'eShop in history after switching');
    await shot('history');
    click('[data-go="nav:home"]');
    click('[data-go="settings"]');
    await shot('settings');
    click('[data-go="close"]');
    click('[data-go="help"]');
    await shot('guide');
    click('[data-go="close"]');
    click('[data-go="mode:mixed"]');
    await wait(() => q('#params')?.innerText.includes('17890') && ready());
    click('[data-go="theme"]');
    await wait(() => document.documentElement.dataset.theme == 'dark' && ready());
    await shot('mixed');
    click('[data-go="nav:devices"]');
    await shot('devices');
    click('[data-go="nav:home"]');
    click('[data-go="mode:gateway"]');
    await wait(() => q('#params')?.innerText.includes('172.') && ready());
    if (q('[data-go="start"]:enabled')) {
      click('[data-go="start"]');
      await wait(() => !!q('[data-go="stop"]') && ready());
      await shot('running');
      click('[data-go="stop"]');
      await wait(() => !!q('[data-go="start"]') && ready());
      report('PASS start / stop');
    } else report('SKIP gateway busy');
    expect(document.documentElement.scrollWidth <= innerWidth, 'window width');
    report('DONE');
  } catch (e) {
    report('FAIL ' + e.message + ' ' + String(e.stack).slice(0, 200));
  }
})();
