// Obscura says nothing about an unhandled rejection. This logs it in a shape
// `events.rs` knows, unless the page prevents the default.
(() => {
  const log = console.error, later = queueMicrotask, str = String;
  const text = r => { try { return str(r?.stack || r); } catch { return 'unprintable reason'; } };
  // Removes a default of Obscura's that marks every rejection as handled.
  onunhandledrejection = null;
  addEventListener('unhandledrejection', e => later(() => {
    if (!e.defaultPrevented) log('bddkit:unhandledrejection', text(e.reason));
  }));
})();
