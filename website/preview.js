const views = document.querySelector('.views');
views.addEventListener('click', (event) => {
  const selected = event.target.closest('button[data-view]');
  if (!selected) return;
  for (const button of views.querySelectorAll('button')) {
    const active = button === selected;
    button.setAttribute('aria-pressed', String(active));
    document.getElementById(button.dataset.view).hidden = !active;
  }
});
