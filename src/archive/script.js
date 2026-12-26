{
  appearance();
  const $ = s => document.querySelector(s);
  const bars = [...document.querySelectorAll('.plot a')];
  const metric = $('#metric'), log = $('#compress'), note = $('#detail');
  const key = 'github-years:' + location.pathname;
  let view = document.body.dataset.view;
  const sort = $('#sort');
  sort.value = document.body.dataset.sort;
  try {
    const saved = JSON.parse(localStorage.getItem(key));
    if (saved?.view === 'grid' || saved?.view === 'table') view = saved.view;
    if ([...sort.options].some(o => o.value === saved?.sort)) sort.value = saved.sort;
  } catch {}
  function display(mode) {
    view = mode;
    for (const id of ['grid','table']) $('#'+id).setAttribute('aria-pressed', id === view);
    document.body.dataset.layout = view;
    const rank = d => sort.value === 'oldest' ? -d.year : +(d[sort.value] ?? d.year);
    for (const list of [$('.cards'),$('tbody')]) {
      const sorted = [...list.children].sort(({dataset:a},{dataset:b}) =>
        rank(b)-rank(a) || b.year-a.year);
      list.append(...sorted);
    }
    try { localStorage.setItem(key,JSON.stringify({view,sort:sort.value})); } catch {}
  }
  $('#grid').onclick = () => display('grid');
  $('#table').onclick = () => display('table');
  sort.onchange = () => display(view);
  function chart() {
    const name = metric.selectedOptions[0].textContent;
    const scale = log.checked ? 'log scale, log(1 + count)' : 'linear scale';
    const size = a => log.checked ? Math.log1p(+a.dataset[metric.value]) : +a.dataset[metric.value];
    const max = Math.max(...bars.map(size)) || 1;
    const reset = () => note.textContent = name + ' · ' + scale;
    reset();
    for (const a of bars) {
      const n = (+a.dataset[metric.value]).toLocaleString('en-US');
      a.style.setProperty('--size',100*size(a)/max+'%');
      a.querySelector('b').textContent = n;
      a.title = a.querySelector('span').textContent + ' · ' + n + ' ' + name.toLowerCase();
      a.setAttribute('aria-label',a.title);
      a.onfocus = a.onmouseenter = () => note.textContent = a.title + ' · ' + scale;
      a.onblur = a.onmouseleave = reset;
    }
  }
  metric.onchange = log.onchange = chart;
  chart();
  display(view);
  document.querySelectorAll('.controls').forEach(c => c.hidden = false);
}
