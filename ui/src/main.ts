import { APP_ID } from '@angular/core';
import { registrarModulo } from '@argos/ui';
import { Modulo } from './app/modulo';

// Define <argos-repos>. Core lo crea, le entrega el objeto argos y lo monta.
// APP_ID propio: los estilos de los componentes no chocan con los de Core.
void registrarModulo('argos.repos', Modulo, [{ provide: APP_ID, useValue: 'argos-repos' }]);
