import { EditorView } from '@codemirror/view';

// CodeMirror inyecta su propia hoja de estilos fuera de Angular.
// En la aplicación empaquetada debe usar el mismo nonce que el Core.
export function estilosEditor() {
  const nonce = document.querySelector('ar-root')?.getAttribute('ngCspNonce');
  return nonce ? EditorView.cspNonce.of(nonce) : [];
}
