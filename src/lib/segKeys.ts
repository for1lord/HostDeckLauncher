// Arrow keys move between adjacent choices in every segmented control.
// One delegated listener keeps keyboard behavior consistent without per-view logic.
export function initSegKeys() {
  document.addEventListener('keydown', (event) => {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    const target = event.target as HTMLElement | null;
    const button = target?.closest<HTMLButtonElement>('.seg > button');
    if (!button || button.disabled || !button.parentElement) return;
    const buttons = [...button.parentElement.querySelectorAll<HTMLButtonElement>(':scope > button:not(:disabled)')];
    if (buttons.length < 2) return;
    const index = buttons.indexOf(button);
    if (index < 0) return;
    const next =
      event.key === 'Home' ? 0
      : event.key === 'End' ? buttons.length - 1
      : event.key === 'ArrowRight' ? (index + 1) % buttons.length
      : (index - 1 + buttons.length) % buttons.length;
    event.preventDefault();
    buttons[next].focus();
    buttons[next].click();
  });
}
