import { inject, DestroyRef } from '@angular/core';
import { RegistroComandos } from '../../../core/comandos/registro-comandos';
import { ErrorArgos } from '../../../core/ipc/tipos';
import { ReposStore } from '../repos.store';

export function registrarComandoJ(id: string, nombre: string, ejecutar: () => void): void {
  const store = inject(ReposStore);
  const quitar = inject(RegistroComandos).registrar([
    { id: `git.${id}`, nombre: `Git: ${nombre}`, ejecutar, cuando: () => store.actual() !== null },
  ]);
  inject(DestroyRef).onDestroy(quitar);
}

export function mensajeJ(error: unknown): string {
  return ErrorArgos.desde(error).message;
}
