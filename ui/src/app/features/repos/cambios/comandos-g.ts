import { RegistroComandos } from '../../../core/comandos/registro-comandos';

export function registrarComandosCambios(
  registro: RegistroComandos,
  acciones: {
    actualizar: () => void;
    hayRepo: () => boolean;
    commit: () => void;
    puedeCommit: () => boolean;
  },
): () => void {
  return registro.registrar([
    {
      id: 'git.actualizar-cambios',
      nombre: 'Git: Actualizar cambios',
      cuando: acciones.hayRepo,
      ejecutar: acciones.actualizar,
    },
    {
      id: 'git.commit',
      nombre: 'Git: Hacer commit',
      cuando: acciones.puedeCommit,
      ejecutar: acciones.commit,
    },
  ]);
}
