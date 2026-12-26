// Apply saved choices before the first paint. CSS handles system changes.
const appearance = (() => {
  const root = document.documentElement;
  const key = 'github-years:appearance:' + location.pathname.replace(/index\.html$/, '');
  function apply(style, mode) {
    root.dataset.style = style;
    root.dataset.mode = mode;
    document.getElementById('night').media = mode === 'system'
      ? '(prefers-color-scheme: dark)' : mode === 'dark' ? 'all' : 'not all';
  }
  try {
    const saved = JSON.parse(localStorage.getItem(key));
    if (['editorial', 'terminal', 'journal', 'raw'].includes(saved?.style) &&
        ['system', 'light', 'dark'].includes(saved?.mode)) apply(saved.style, saved.mode);
  } catch {}
  return () => {
    const style = document.getElementById('style');
    const mode = document.getElementById('mode');
    style.value = root.dataset.style;
    mode.value = root.dataset.mode;
    style.onchange = mode.onchange = () => {
      apply(style.value, mode.value);
      try {
        localStorage.setItem(key, JSON.stringify({style: style.value, mode: mode.value}));
      } catch {}
    };
    document.querySelector('.appearance').hidden = false;
  };
})();
