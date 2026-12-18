const MS_DIA = 24 * 60 * 60 * 1000;

/** «hoy», «ayer», «hace 3 días» o la fecha corta si pasó más de una semana. */
export function fechaCorta(iso: string, ahora: Date = new Date()): string {
  const fecha = new Date(iso);
  if (Number.isNaN(fecha.getTime())) return '';
  const dias = Math.round((inicioDelDia(ahora) - inicioDelDia(fecha)) / MS_DIA);
  if (dias <= 0) return 'hoy';
  if (dias === 1) return 'ayer';
  if (dias < 7) return `hace ${dias} días`;
  return fecha.toLocaleDateString('es', {
    day: 'numeric',
    month: 'short',
    year: fecha.getFullYear() === ahora.getFullYear() ? undefined : 'numeric',
  });
}

/** Fecha y hora completas, para el detalle de un commit. */
export function fechaLarga(iso: string): string {
  const fecha = new Date(iso);
  if (Number.isNaN(fecha.getTime())) return '';
  return fecha.toLocaleString('es', { dateStyle: 'medium', timeStyle: 'short' });
}

function inicioDelDia(fecha: Date): number {
  return new Date(fecha.getFullYear(), fecha.getMonth(), fecha.getDate()).getTime();
}
