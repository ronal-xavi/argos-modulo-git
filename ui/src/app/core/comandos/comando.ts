/** Un comando que la paleta puede mostrar y ejecutar. */
export interface Comando {
  /** Único en toda la app, por ejemplo `texto.ordenar-az`. */
  id: string;
  /** Texto que ve la persona, con su grupo: `Texto: Ordenar líneas (A → Z)`. */
  nombre: string;
  /** Atajo para mostrar junto al nombre, como `⌘⇧P`. Solo informa; no lo escucha. */
  atajo?: string;
  /** Cuándo aplica. Si no está, aplica siempre. Puede leer señales. */
  cuando?: () => boolean;
  ejecutar: () => void;
}
