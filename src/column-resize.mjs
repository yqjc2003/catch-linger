const STORAGE_KEY = 'column-widths';
const DEFAULT_WIDTHS = { sidebar: 176, library: 400 };
const clamp = (value, min, max) => Math.min(Math.max(value, min), Math.max(min, max));

export function initColumnResize(workspace) {
  const handles = {
    sidebar: workspace.querySelector('.column-resizer-sidebar'),
    library: workspace.querySelector('.column-resizer-library'),
  };
  let widths = { ...DEFAULT_WIDTHS };
  try {
    const saved = JSON.parse(localStorage.getItem(STORAGE_KEY));
    for (const key of Object.keys(widths)) {
      if (Number.isFinite(saved?.[key]) && saved[key] > 0) widths[key] = saved[key];
    }
  } catch { /* 使用默认栏宽 */ }

  function apply() {
    const available = workspace.clientWidth;
    const compact = window.matchMedia('(max-width: 1000px)').matches;
    const sidebar = clamp(widths.sidebar, 110, available - (compact ? 180 : 420));
    const library = clamp(widths.library, 200, available - sidebar - 220);
    workspace.style.setProperty('--sidebar-width', `${sidebar}px`);
    workspace.style.setProperty('--library-width', `${library}px`);
    handles.sidebar.setAttribute('aria-valuenow', String(Math.round(sidebar)));
    handles.sidebar.setAttribute('aria-valuemin', '110');
    handles.sidebar.setAttribute('aria-valuemax', String(Math.max(110, available - (compact ? 180 : 420))));
    handles.library.setAttribute('aria-valuenow', String(Math.round(library)));
    handles.library.setAttribute('aria-valuemin', '200');
    handles.library.setAttribute('aria-valuemax', String(Math.max(200, available - sidebar - 220)));
    return { sidebar, library };
  }

  function save() {
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(widths)); } catch { /* 本次会话仍可调整 */ }
  }

  for (const [key, handle] of Object.entries(handles)) {
    handle.addEventListener('pointerdown', (event) => {
      if (event.button !== 0) return;
      event.preventDefault();
      const startX = event.clientX;
      const initial = { ...widths };
      const startWidth = apply()[key];
      handle.setPointerCapture(event.pointerId);
      handle.classList.add('is-dragging');
      document.body.classList.add('resizing-columns');
      const move = (e) => {
        widths[key] = startWidth + e.clientX - startX;
        widths[key] = apply()[key];
      };
      const finish = (e) => {
        handle.removeEventListener('pointermove', move);
        handle.removeEventListener('pointerup', finish);
        handle.removeEventListener('pointercancel', finish);
        handle.classList.remove('is-dragging');
        document.body.classList.remove('resizing-columns');
        if (e.type === 'pointercancel') { widths = initial; apply(); } else save();
      };
      handle.addEventListener('pointermove', move);
      handle.addEventListener('pointerup', finish);
      handle.addEventListener('pointercancel', finish);
    });
    handle.addEventListener('keydown', (event) => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
      event.preventDefault();
      widths[key] = apply()[key] + (event.key === 'ArrowRight' ? 10 : -10);
      widths[key] = apply()[key];
      save();
    });
  }
  window.addEventListener('resize', apply);
  apply();
}
