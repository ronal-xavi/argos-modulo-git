import { estilosEditor } from './estilos-editor';
import {
  defaultKeymap,
  history,
  historyKeymap,
  indentLess,
  indentMore,
} from '@codemirror/commands';
import { html } from '@codemirror/lang-html';
import { css } from '@codemirror/lang-css';
import { java } from '@codemirror/lang-java';
import { javascript } from '@codemirror/lang-javascript';
import { json, jsonLanguage } from '@codemirror/lang-json';
import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
import { rust } from '@codemirror/lang-rust';
import { sql } from '@codemirror/lang-sql';
import { xml } from '@codemirror/lang-xml';
import { yaml } from '@codemirror/lang-yaml';
import {
  HighlightStyle,
  Language,
  LanguageSupport,
  indentUnit,
  syntaxHighlighting,
} from '@codemirror/language';
import * as busqueda from '@codemirror/search';
import { Compartment, EditorState, Extension, StateEffect, Text } from '@codemirror/state';
import {
  Decoration,
  DecorationSet,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
  ViewPlugin,
} from '@codemirror/view';
import { highlightTree, tags } from '@lezer/highlight';
import type { Preferencias } from '../../../core/preferencias/preferencias.service';
import type { TokenLinea } from '../../../shared/diff/resaltar-diff';
import { configuracionClaves, configuracionSecciones, shell } from './lenguajes-simples';

const colores = HighlightStyle.define([
  {
    tag: [tags.keyword, tags.heading, tags.tagName, tags.processingInstruction],
    class: 'tk-k',
  },
  // Constantes, funciones y tipos: en el editor se ven como antes (`tk-l` con el
  // color de las palabras clave; `tk-f` y `tk-t` sin color); la ventana de código
  // de Markdown les da su propio color.
  { tag: [tags.bool, tags.null], class: 'tk-l' },
  { tag: tags.function(tags.variableName), class: 'tk-f' },
  { tag: [tags.typeName, tags.className], class: 'tk-t' },
  { tag: [tags.string, tags.special(tags.string), tags.monospace], class: 'tk-s' },
  { tag: tags.number, class: 'tk-n' },
  { tag: [tags.attributeName, tags.propertyName, tags.annotation], class: 'tk-a' },
  { tag: tags.comment, class: 'tk-c' },
]);

// En los diffs también distinguimos identificadores y operadores, sin cambiar
// las clases usadas por el editor ni por las ventanas de código de Markdown.
const coloresDiff = HighlightStyle.define([
  ...colores.specs,
  { tag: tags.variableName, class: 'tk-v' },
  { tag: tags.function(tags.propertyName), class: 'tk-f' },
  { tag: tags.constant(tags.variableName), class: 'tk-l' },
  { tag: tags.operator, class: 'tk-op' },
  { tag: tags.punctuation, class: 'tk-p' },
]);

// La gramática de Java marca también las llamadas e importaciones como
// identificadores. Refinamos solo esos tokens, nunca cadenas ni comentarios.
function claseJava(texto: string, desde: number, hasta: number, clase: string): string {
  if (clase !== 'tk-v') return clase;
  if (texto[desde - 1] === '@') return 'tk-an';
  const nombre = texto.slice(desde, hasta);
  let siguiente = hasta;
  while (texto[siguiente] === ' ' || texto[siguiente] === '\t') siguiente++;
  if (texto[siguiente] === '(') return 'tk-f';
  if (/^[A-Z][A-Z0-9_]+$/.test(nombre)) return 'tk-l';
  if (/^\p{Lu}/u.test(nombre)) return 'tk-t';
  if (texto[desde - 1] === '.' || texto[hasta] === '.') return 'tk-a';
  return clase;
}

const tema = EditorView.theme({
  '&': {
    height: '100%',
    backgroundColor: 'var(--code-bg)',
    color: 'var(--fg)',
    fontSize: 'var(--code-fs)',
  },
  '&.cm-focused': { outline: '2px solid var(--accent)', outlineOffset: '-2px' },
  '.cm-scroller': {
    fontFamily: 'var(--code-font)',
    lineHeight: '1.6',
    fontVariantLigatures: 'none',
  },
  '.ln': { padding: '0 10px' },
  '.cm-gutters': {
    backgroundColor: 'var(--code-bg)',
    color: 'var(--faint)',
    borderColor: 'var(--line)',
  },
  '.cm-lineNumbers .cm-gutterElement': { minWidth: '51px', paddingRight: '10px' },
  '.cm-activeLine': { backgroundColor: 'color-mix(in srgb, var(--accent) 7%, transparent)' },
  '.cm-activeLineGutter': { color: 'var(--fg)', backgroundColor: 'var(--code-bg)' },
  '.cm-content': { padding: '10px 0 24px', caretColor: 'var(--fg)' },
  '.cm-content ::selection, .cm-content::selection': { backgroundColor: 'var(--sel)' },
  '.cm-panels': { display: 'none' },
  '.cm-searchMatch': { backgroundColor: 'color-mix(in srgb, var(--warn) 30%, transparent)' },
  '.cm-searchMatch-selected': {
    backgroundColor: 'color-mix(in srgb, var(--accent) 50%, transparent)',
    outline: '1px solid var(--accent)',
  },
  '.tk-k': { color: 'var(--accent)' },
  '.tk-l': { color: 'var(--accent)' },
  '.tk-s': { color: 'var(--ok)' },
  '.tk-n': { color: 'var(--info)' },
  '.tk-a': { color: 'var(--lock)' },
  // Comentarios en gris y cursiva, para que se distingan en todos los lenguajes.
  '.tk-c': { color: 'var(--faint)', fontStyle: 'italic' },
});

/** Archivos que se reconocen por el nombre completo, no por la extensión. */
const POR_NOMBRE: Readonly<Record<string, () => Extension>> = {
  dockerfile: () => shell,
  makefile: () => shell,
  '.gitignore': () => shell,
  '.dockerignore': () => shell,
  '.npmignore': () => shell,
  '.editorconfig': () => configuracionSecciones,
  '.gitconfig': () => configuracionSecciones,
  '.npmrc': () => configuracionClaves,
};

function lenguaje(ruta: string): Extension {
  const nombre = ruta.split('/').pop()?.toLowerCase() ?? '';
  // `.env` y `.env.<algo>` (`.env.sonar`, `.env.local`...): variables de entorno.
  if (nombre === '.env' || nombre.startsWith('.env.')) return configuracionClaves;
  const porNombre = POR_NOMBRE[nombre];
  if (porNombre) return porNombre();
  switch (nombre.split('.').pop()) {
    case 'md':
    case 'markdown':
      return markdown({ base: markdownLanguage, addKeymap: false });
    case 'json':
      return json();
    case 'ts':
    case 'mts':
    case 'cts':
      return javascript({ typescript: true });
    case 'tsx':
      return javascript({ typescript: true, jsx: true });
    case 'jsx':
      return javascript({ jsx: true });
    case 'js':
    case 'mjs':
    case 'cjs':
      return javascript();
    case 'java':
    case 'gradle':
    case 'kt':
    case 'kts':
    case 'groovy':
    case 'scala':
      // Misma familia de sintaxis: comentarios `//` y `/* */`, textos y números.
      return java();
    case 'rs':
      return rust();
    case 'yaml':
    case 'yml':
      return yaml();
    case 'xml':
    case 'svg':
    case 'drawio':
    case 'xhtml':
      return xml();
    case 'html':
    case 'htm':
      return html();
    case 'css':
    case 'scss':
    case 'less':
      return css();
    case 'properties':
    case 'conf':
    case 'cfg':
    case 'env':
      return configuracionClaves;
    case 'toml':
    case 'ini':
      return configuracionSecciones;
    case 'sh':
    case 'bash':
    case 'zsh':
    case 'fish':
      return shell;
    case 'sql':
      return sql();
    default:
      return [];
  }
}

const marcaLinea = Decoration.line({ attributes: { class: 'ln' } });

function marcarLineas(vista: EditorView): DecorationSet {
  const { doc } = vista.state;
  const { from, to } = vista.viewport;
  const primera = doc.lineAt(from).number;
  const ultima = doc.lineAt(to).number;
  const marcas = [];
  for (let numero = primera; numero <= ultima; numero++) {
    marcas.push(marcaLinea.range(doc.line(numero).from));
  }
  return Decoration.set(marcas);
}

// El visor conserva su clase de línea para los estilos y el recorrido del módulo.
const lineasDeCodigo = ViewPlugin.define(
  (vista) => ({
    decoraciones: marcarLineas(vista),
    update(cambio) {
      if (cambio.docChanged || cambio.viewportChanged) {
        this.decoraciones = marcarLineas(cambio.view);
      }
    },
  }),
  { decorations: (plugin) => plugin.decoraciones },
);

const ajuste = new Compartment();
const numeros = new Compartment();
const lineaActual = new Compartment();
const sangria = new Compartment();
const lenguajeActivo = new Compartment();
const LIMITE_LINEA_AJUSTABLE = 20_000;

export type PreferenciasEditor = Pick<
  Preferencias,
  'ajusteLinea' | 'numerosLinea' | 'lineaActual' | 'sangria'
>;

function ajustar(doc: Text, activo: boolean): Extension {
  if (!activo) return [];
  for (const linea of doc.iterLines()) {
    if (linea.length > LIMITE_LINEA_AJUSTABLE) return [];
  }
  return EditorView.lineWrapping;
}

function resaltarLinea(activo: boolean): Extension {
  return activo ? [highlightActiveLine(), highlightActiveLineGutter()] : [];
}

function indentar(tamano: number): Extension {
  return [indentUnit.of(' '.repeat(tamano)), EditorState.tabSize.of(tamano)];
}

export function actualizarPreferenciasEditor(
  editor: EditorState,
  antes: PreferenciasEditor,
  preferencias: PreferenciasEditor,
): EditorState {
  const efectos: StateEffect<unknown>[] = [];
  if (antes.ajusteLinea !== preferencias.ajusteLinea)
    efectos.push(ajuste.reconfigure(ajustar(editor.doc, preferencias.ajusteLinea)));
  if (antes.numerosLinea !== preferencias.numerosLinea)
    efectos.push(numeros.reconfigure(preferencias.numerosLinea ? lineNumbers() : []));
  if (antes.lineaActual !== preferencias.lineaActual)
    efectos.push(lineaActual.reconfigure(resaltarLinea(preferencias.lineaActual)));
  if (antes.sangria !== preferencias.sangria)
    efectos.push(sangria.reconfigure(indentar(preferencias.sangria)));
  return efectos.length ? editor.update({ effects: efectos }).state : editor;
}

export function cambiarLenguaje(editor: EditorState, ruta: string): EditorState {
  return editor.update({ effects: lenguajeActivo.reconfigure(lenguaje(ruta)) }).state;
}

export function estadoEditor(
  ruta: string,
  texto: string,
  preferencias: PreferenciasEditor,
): EditorState {
  const doc = Text.of(texto.split(/\r\n?|\n/));
  return EditorState.create({
    doc,
    extensions: [
      estilosEditor(),
      tema,
      numeros.of(preferencias.numerosLinea ? lineNumbers() : []),
      lineaActual.of(resaltarLinea(preferencias.lineaActual)),
      lineasDeCodigo,
      sangria.of(indentar(preferencias.sangria)),
      ajuste.of(ajustar(doc, preferencias.ajusteLinea)),
      EditorView.contentAttributes.of({ 'aria-label': 'Editor de código', spellcheck: 'false' }),
      history(),
      keymap.of([
        { key: 'Tab', run: indentMore, shift: indentLess },
        {
          key: 'Alt-z',
          run: (vista) => {
            vista.dispatch({
              effects: ajuste.reconfigure(vista.lineWrapping ? [] : EditorView.lineWrapping),
            });
            return true;
          },
        },
        ...defaultKeymap,
        ...historyKeymap,
      ]),
      lenguajeActivo.of(lenguaje(ruta)),
      syntaxHighlighting(colores),
      busqueda.search({
        createPanel: (view) => ({ dom: view.dom.ownerDocument.createElement('div') }),
      }),
    ],
  });
}

/** Parser del lenguaje que `lenguaje(ruta)` elige; `null` si el archivo no tiene uno. */
function parserDe(extension: Extension): Language['parser'] | null {
  if (extension instanceof LanguageSupport) return extension.language.parser;
  if (extension instanceof Language) return extension.parser;
  return null;
}

/**
 * Colorea `texto` con la gramática del editor para `ruta` y sus mismas clases
 * (`colores`), sin montar un editor. Devuelve cada línea como una lista de
 * trozos `{ texto, clase }`; sin lenguaje, cada línea es un solo trozo sin clase.
 */
export function resaltarLineas(texto: string, ruta: string, modo?: 'diff'): TokenLinea[][] {
  const lineas: TokenLinea[][] = [[]];
  const agregar = (desde: number, hasta: number, clase: string): void => {
    let inicio = desde;
    while (inicio < hasta) {
      const salto = texto.indexOf('\n', inicio);
      const fin = salto === -1 || salto >= hasta ? hasta : salto;
      if (fin > inicio) lineas[lineas.length - 1].push({ texto: texto.slice(inicio, fin), clase });
      if (fin < hasta) lineas.push([]);
      inicio = fin < hasta ? fin + 1 : hasta;
    }
  };
  let posicion = 0;
  const parser = parserDe(lenguaje(ruta));
  if (parser) {
    const esJava = modo === 'diff' && /\.java$/i.test(ruta);
    highlightTree(
      parser.parse(texto),
      modo === 'diff' ? coloresDiff : colores,
      (desde, hasta, clase) => {
        agregar(posicion, desde, '');
        agregar(desde, hasta, esJava ? claseJava(texto, desde, hasta, clase) : clase);
        posicion = hasta;
      },
    );
  }
  agregar(posicion, texto.length, '');
  return lineas;
}

export { isolateHistory, redo, undo } from '@codemirror/commands';
export { Transaction } from '@codemirror/state';
export { EditorView, busqueda };
export const parserJson = jsonLanguage.parser;
