type MotorEditor = typeof import('./configuracion');

let carga: Promise<MotorEditor> | undefined;
let motor: MotorEditor | undefined;

export function cargarEditor(): Promise<MotorEditor> {
  return (carga ??= import('./configuracion')
    .then((modulo) => (motor = modulo))
    .catch((error: unknown) => {
      carga = undefined;
      throw error;
    }));
}

/** Los estados de texto se publican después de cargar su motor. */
export function motorEditor(): MotorEditor {
  if (!motor) throw new Error('El motor del editor aún no está disponible');
  return motor;
}

/** `resaltarLineas` del editor, con la misma carga perezosa (no entra al bundle inicial). */
export function cargarResaltado(): Promise<MotorEditor['resaltarLineas']> {
  return cargarEditor().then((modulo) => modulo.resaltarLineas);
}

/** `resaltarLineas` si el motor ya cargó, para colorear sin esperar (y sin parpadeo); si no, `null`. */
export function resaltadoListo(): MotorEditor['resaltarLineas'] | null {
  return motor?.resaltarLineas ?? null;
}
