import { StreamLanguage, StreamParser, StringStream } from '@codemirror/language';

/**
 * Lenguajes de línea para archivos que CodeMirror no trae: variables de
 * entorno, `.properties`, `.toml`, `.ini`, shell, `Dockerfile`, `Makefile` y
 * `.gitignore`. Distinguen comentarios, claves, secciones, textos y números.
 * Los nombres de token (`comment`, `propertyName`...) son etiquetas de
 * `@lezer/highlight`, así que usan los colores del tema del editor.
 */
interface Opciones {
  /** Caracteres que empiezan un comentario de línea. */
  comentarios: readonly string[];
  /** `CLAVE=valor` o `clave: valor` al inicio de la línea. */
  claves?: boolean;
  /** `[sección]` al inicio de la línea. */
  secciones?: boolean;
  /** Variables de shell: `$VAR` y `${VAR}`. */
  variables?: boolean;
}

interface Estado {
  /** Ya pasó el `=` o `:` de la línea: lo que sigue es el valor. */
  enValor: boolean;
}

/** Parser de línea; se exporta para probarlo sin montar un editor. */
export function parserDeLinea(nombre: string, o: Opciones): StreamParser<Estado> {
  return {
    name: nombre,
    startState: () => ({ enValor: false }),
    token(stream: StringStream, estado: Estado): string | null {
      if (stream.sol()) estado.enValor = false;
      if (stream.eatSpace()) return null;
      const anterior = stream.pos === 0 ? ' ' : stream.string.charAt(stream.pos - 1);
      // Solo es comentario al inicio o tras un espacio: `http://x/#ancla` no lo es.
      if (o.comentarios.includes(stream.peek() ?? '') && /\s/.test(anterior)) {
        stream.skipToEnd();
        return 'comment';
      }
      if (o.secciones && stream.sol() && stream.match(/^\[[^\]]*\]/)) return 'heading';
      if (o.claves && !estado.enValor) {
        if (stream.match(/^(?:export\s+)?[\w.-]+(?=\s*[=:])/)) return 'propertyName';
        if (stream.match(/^\s*[=:]/)) {
          estado.enValor = true;
          return 'operator';
        }
      }
      if (stream.match(/^"(?:[^"\\]|\\.)*"?/) || stream.match(/^'[^']*'?/)) return 'string';
      if (o.variables && stream.match(/^\$(?:\{[^}]*\}?|\w+)/)) return 'variableName';
      if (stream.match(/^-?\d+(?:\.\d+)?\b/)) return 'number';
      stream.next();
      return null;
    },
    languageData: { commentTokens: { line: o.comentarios[0] } },
  };
}

export const PARSER_CLAVES = parserDeLinea('config', { comentarios: ['#', '!'], claves: true });
export const PARSER_SECCIONES = parserDeLinea('ini', {
  comentarios: ['#', ';'],
  claves: true,
  secciones: true,
});
export const PARSER_SHELL = parserDeLinea('shell', { comentarios: ['#'], variables: true });

/** `.env`, `.env.<algo>`, `.properties`, `.conf`, `.npmrc`... */
export const configuracionClaves = StreamLanguage.define(PARSER_CLAVES);

/** `.toml`, `.ini`, `.editorconfig`, `.gitconfig`: además, `[secciones]` y `;`. */
export const configuracionSecciones = StreamLanguage.define(PARSER_SECCIONES);

/** Shell, `Dockerfile`, `Makefile`, `.gitignore`: comentarios con `#` y variables. */
export const shell = StreamLanguage.define(PARSER_SHELL);
