/** Mantiene la tabulación dentro de un diálogo ARIA personalizado. */
export function atraparTabulacion(evento: KeyboardEvent, contenedor: HTMLElement | null): void {
  if (evento.key !== 'Tab' || !contenedor) return;
  const controles = [
    ...contenedor.querySelectorAll<HTMLElement>(
      'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])',
    ),
  ].filter(
    (elemento) => elemento.getAttribute('aria-hidden') !== 'true' && !elemento.closest('[hidden]'),
  );
  if (!controles.length) {
    evento.preventDefault();
    contenedor.focus();
    return;
  }
  const primero = controles[0];
  const ultimo = controles.at(-1)!;
  const fuera = !contenedor.contains(document.activeElement);
  if (fuera || (evento.shiftKey && document.activeElement === primero)) {
    evento.preventDefault();
    (evento.shiftKey && !fuera ? ultimo : primero).focus();
  } else if (!evento.shiftKey && document.activeElement === ultimo) {
    evento.preventDefault();
    primero.focus();
  }
}
