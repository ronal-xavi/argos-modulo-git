/**
 * Copia `texto` al portapapeles. El WebView de macOS a veces rechaza
 * `navigator.clipboard`, así que primero copia con un campo oculto y
 * `execCommand('copy')`, que se resuelve en el mismo clic, y si no puede, con
 * la API del portapapeles. Devuelve si lo logró.
 */
export async function copiarTexto(doc: Document, texto: string): Promise<boolean> {
  return copiarConCampo(doc, texto) || (await copiarConApi(texto));
}

function copiarConCampo(doc: Document, texto: string): boolean {
  const activo = doc.activeElement as HTMLElement | null;
  const campo = doc.createElement('textarea');
  campo.value = texto;
  campo.setAttribute('readonly', '');
  campo.style.position = 'fixed';
  campo.style.opacity = '0';
  campo.style.pointerEvents = 'none';
  doc.body.appendChild(campo);
  campo.select();
  let ok: boolean;
  try {
    ok = doc.execCommand('copy');
  } catch {
    ok = false;
  }
  campo.remove();
  activo?.focus?.();
  return ok;
}

async function copiarConApi(texto: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(texto);
    return true;
  } catch {
    return false;
  }
}
