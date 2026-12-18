//! Lote I: stash y descartar cambios.
//!
//! Reglas de este caso de uso: los archivos protegidos se listan pero su diff
//! nunca se lee ni se descartan; descartar y eliminar no se pueden deshacer, así
//! que la confirmación vive en la interfaz; los archivos sin seguimiento nunca
//! se borran con `git clean`: van a la Papelera.

use crate::adapters::git::Git;
use crate::adapters::git::stash::{self as git_stash, ArchivoStash, EntradaEstado};
use crate::domain::protegidos::es_protegido;
use crate::error::{ArgosError, Resultado};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Component, Path};

const MAX_NOMBRE: usize = 200;
const MAX_RUTAS: usize = 5000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArchivoDeStash {
    pub ruta: String,
    pub estado: String,
    pub no_seguido: bool,
    pub protegido: bool,
    /// Líneas agregadas y quitadas. Sin cifras en binarios y protegidos.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agregadas: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quitadas: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Stash {
    pub indice: usize,
    pub referencia: String,
    pub nombre: String,
    pub rama: Option<String>,
    pub fecha: String,
    pub archivos: Vec<ArchivoDeStash>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiffStash {
    pub ruta: String,
    pub texto: String,
    pub truncado: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoDescarte {
    /// Archivos que volvieron al estado de HEAD.
    pub restaurados: usize,
    /// Archivos nuevos que se movieron a la Papelera.
    pub a_papelera: usize,
    /// Rutas que no se tocaron: protegidas, sin cambios o que no son archivos.
    pub omitidos: Vec<String>,
}

fn dominio(codigo: &'static str, mensaje: impl Into<String>) -> ArgosError {
    ArgosError::Dominio {
        codigo,
        mensaje: mensaje.into(),
    }
}

fn nombre_de(ruta: &str) -> &str {
    ruta.rsplit('/').next().unwrap_or(ruta)
}

fn exigir_existente(git: &Git, indice: usize) -> Resultado<()> {
    if git_stash::existe(git, indice)? {
        Ok(())
    } else {
        Err(dominio(
            "stash_inexistente",
            "Ese stash ya no existe: la lista cambió",
        ))
    }
}

fn limpiar_nombre(nombre: &str) -> Resultado<String> {
    let n = nombre.trim();
    if n.chars().any(char::is_control) {
        return Err(dominio(
            "nombre_invalido",
            "El nombre no puede tener saltos de línea ni caracteres de control",
        ));
    }
    if n.chars().count() > MAX_NOMBRE {
        return Err(dominio(
            "nombre_invalido",
            format!("El nombre admite hasta {MAX_NOMBRE} caracteres"),
        ));
    }
    Ok(n.to_string())
}

/// Una ruta relativa al repo, sin `..`, sin raíz y sin bytes nulos.
fn validar_ruta(ruta: &str) -> Resultado<()> {
    let p = Path::new(ruta);
    if ruta.is_empty()
        || ruta.contains('\0')
        || p.is_absolute()
        || p.components().any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(ArgosError::RutaInvalida(ruta.to_string()));
    }
    Ok(())
}

/// Stashes con la lista de sus archivos. Los archivos protegidos llevan `protegido`.
pub fn listar(git: &Git) -> Resultado<Vec<Stash>> {
    git_stash::listar(git)?
        .into_iter()
        .map(|e| {
            let archivos = git_stash::archivos(git, e.indice)?
                .into_iter()
                .map(|a| {
                    let protegido = es_protegido(nombre_de(&a.ruta));
                    let cifras = a.cifras.filter(|_| !protegido);
                    ArchivoDeStash {
                        protegido,
                        ruta: a.ruta,
                        estado: a.estado,
                        no_seguido: a.no_seguido,
                        agregadas: cifras.map(|c| c.0),
                        quitadas: cifras.map(|c| c.1),
                    }
                })
                .collect();
            Ok(Stash {
                indice: e.indice,
                referencia: git_stash::referencia(e.indice),
                nombre: e.nombre,
                rama: e.rama,
                fecha: e.fecha,
                archivos,
            })
        })
        .collect()
}

/// Diff de un archivo de un stash. Un archivo protegido nunca se lee.
pub fn diff(git: &Git, indice: usize, ruta: &str) -> Resultado<DiffStash> {
    exigir_existente(git, indice)?;
    if es_protegido(nombre_de(ruta)) {
        return Err(ArgosError::Protegido(nombre_de(ruta).to_string()));
    }
    let archivo: ArchivoStash = git_stash::archivos(git, indice)?
        .into_iter()
        .find(|a| a.ruta == ruta)
        .ok_or_else(|| ArgosError::RutaInvalida(ruta.to_string()))?;
    let (texto, truncado) = git_stash::diff(git, indice, &archivo)?;
    Ok(DiffStash {
        ruta: ruta.to_string(),
        texto,
        truncado,
    })
}

/// Guarda en stash solo los archivos de `rutas` (vacío = todos). Cada ruta
/// debe tener cambios en el repositorio: no se aceptan rutas libres.
pub fn guardar_seleccion(
    git: &Git,
    nombre: &str,
    incluir_no_seguidos: bool,
    rutas: &[String],
) -> Resultado<()> {
    let nombre = limpiar_nombre(nombre)?;
    if !git_stash::hay_cambios(git, incluir_no_seguidos)? {
        return Err(dominio(
            "stash_vacio",
            "No hay cambios para guardar en stash",
        ));
    }
    if !rutas.is_empty() {
        let locales = git_stash::estado(git)?;
        let conocida = |ruta: &String| {
            locales.iter().any(|e| {
                (e.ruta == *ruta || e.origen.as_ref() == Some(ruta))
                    && (incluir_no_seguidos || e.x != '?')
            })
        };
        if let Some(ajena) = rutas.iter().find(|r| !conocida(r)) {
            return Err(dominio(
                "sin_cambios_marcados",
                format!("«{ajena}» no tiene cambios que guardar en stash"),
            ));
        }
    }
    let nombre = if nombre.is_empty() {
        "WIP".to_string()
    } else {
        nombre
    };
    git_stash::guardar_rutas(git, &nombre, incluir_no_seguidos, rutas)
}

/// Entradas locales que el stash reemplazaría.
fn coincidencias(locales: &[EntradaEstado], del_stash: &[ArchivoStash]) -> Vec<EntradaEstado> {
    let rutas: HashSet<&str> = del_stash.iter().map(|a| a.ruta.as_str()).collect();
    locales
        .iter()
        .filter(|e| {
            rutas.contains(e.ruta.as_str())
                || e.origen.as_deref().is_some_and(|o| rutas.contains(o))
        })
        .cloned()
        .collect()
}

/// `pop` (`mantener = false`) o `apply` (`mantener = true`).
///
/// Si el stash toca archivos con cambios locales, falla con `cambios_locales`
/// y la lista de archivos, salvo que `reemplazar` sea `true`: entonces esos
/// archivos vuelven a HEAD (los nuevos van a la Papelera) antes de aplicar.
pub fn recuperar(git: &Git, indice: usize, mantener: bool, reemplazar: bool) -> Resultado<()> {
    exigir_existente(git, indice)?;
    let del_stash = git_stash::archivos(git, indice)?;
    let locales = git_stash::estado(git)?;
    let cruzan = coincidencias(&locales, &del_stash);
    exigir_o_reemplazar(git, &cruzan, reemplazar)?;
    let salida = git_stash::aplicar(git, indice, !mantener)?;
    if salida.codigo == 0 {
        return Ok(());
    }
    let texto = format!("{}{}", salida.stdout, salida.stderr);
    let sin_resolver = git_stash::estado(git)
        .map(|l| l.iter().any(EntradaEstado::con_conflicto))
        .unwrap_or(false);
    if texto.contains("CONFLICT") || sin_resolver {
        Err(dominio(
            "conflicto",
            "Al recuperar hubo conflictos. Resuélvelos en Cambios; el stash se conserva",
        ))
    } else {
        Err(ArgosError::GitFallo {
            codigo: salida.codigo,
            mensaje: texto.trim().chars().take(2000).collect(),
        })
    }
}

/// Sin `reemplazar`, falla con `cambios_locales` si el stash pisa cambios
/// locales. Con `reemplazar`, esos archivos vuelven a HEAD (los nuevos van a la Papelera).
fn exigir_o_reemplazar(git: &Git, cruzan: &[EntradaEstado], reemplazar: bool) -> Resultado<()> {
    if cruzan.is_empty() {
        return Ok(());
    }
    if !reemplazar {
        let nombres: Vec<&str> = cruzan.iter().map(|e| e.ruta.as_str()).collect();
        return Err(dominio(
            "cambios_locales",
            format!(
                "Estos archivos tienen cambios locales y se reemplazarían: {}",
                nombres.join(", ")
            ),
        ));
    }
    let mut restaurar = Vec::new();
    let mut nuevos = Vec::new();
    for e in cruzan
        .iter()
        .filter(|e| !es_protegido(nombre_de(&e.ruta)) && !e.con_conflicto())
    {
        if e.sin_seguimiento() {
            nuevos.push(e.ruta.clone());
        } else if !matches!(e.x, 'A' | 'R' | 'C') {
            restaurar.push(e.ruta.clone());
        }
    }
    git_stash::restaurar_desde_head(git, &restaurar)?;
    for ruta in &nuevos {
        git_stash::enviar_a_papelera(git, ruta)?;
    }
    Ok(())
}

/// Recupera solo `rutas` de un stash (`apply` si `mantener`, si no `pop`). Con
/// todas sus rutas es [`recuperar`].
///
/// Git no tiene pop parcial: cada archivo elegido se escribe con su versión del
/// stash y, en un pop, el stash se rehace sin esos archivos (queda primero en la
/// lista, como al renombrar). Si un archivo cambió en la rama desde que se
/// guardó el stash, falla con `conflicto` sin tocar nada: combinar cambios solo
/// lo hace la recuperación completa. Los cambios locales se tratan como en [`recuperar`].
pub fn recuperar_archivos(
    git: &Git,
    indice: usize,
    rutas: &[String],
    mantener: bool,
    reemplazar: bool,
) -> Resultado<()> {
    exigir_existente(git, indice)?;
    let del_stash = git_stash::archivos(git, indice)?;
    let mut elegidos: Vec<ArchivoStash> = Vec::new();
    for ruta in rutas {
        validar_ruta(ruta)?;
        let archivo = del_stash.iter().find(|a| &a.ruta == ruta).ok_or_else(|| {
            dominio(
                "sin_cambios_marcados",
                format!("«{ruta}» no está en este stash"),
            )
        })?;
        if !elegidos.iter().any(|a| a.ruta == archivo.ruta) {
            elegidos.push(archivo.clone());
        }
    }
    if elegidos.is_empty() {
        return Err(dominio(
            "sin_cambios_marcados",
            "Marca al menos un archivo para recuperar",
        ));
    }
    if elegidos.len() == del_stash.len() {
        return recuperar(git, indice, mantener, reemplazar);
    }

    let referencia = git_stash::referencia(indice);
    let (nuevos, seguidos): (Vec<&ArchivoStash>, Vec<&ArchivoStash>) =
        elegidos.iter().partition(|a| a.no_seguido);
    let seguidos: Vec<String> = seguidos.iter().map(|a| a.ruta.clone()).collect();
    let nuevos: Vec<String> = nuevos.iter().map(|a| a.ruta.clone()).collect();
    let todas: Vec<String> = elegidos.iter().map(|a| a.ruta.clone()).collect();
    let en_head = git_stash::entradas(git, "HEAD", &todas)?;
    let en_base = git_stash::entradas(git, &format!("{referencia}^1"), &seguidos)?;
    let locales = git_stash::estado(git)?;
    let cruzan = coincidencias(&locales, &elegidos);
    let cambio_en_la_rama = seguidos
        .iter()
        .find(|r| en_head.get(*r) != en_base.get(*r))
        .or_else(|| {
            nuevos.iter().find(|r| {
                en_head.contains_key(*r)
                    || (!cruzan.iter().any(|e| &e.ruta == *r)
                        && git.carpeta().join(r).symlink_metadata().is_ok())
            })
        });
    if let Some(ruta) = cambio_en_la_rama {
        return Err(dominio(
            "conflicto",
            format!(
                "«{ruta}» cambió en la rama desde que se guardó el stash. Recupera el stash completo para combinar los cambios"
            ),
        ));
    }

    // El stash nuevo se arma antes de tocar el árbol de trabajo: si falla, nada cambió.
    let rehecho = if mantener {
        None
    } else {
        Some(stash_sin(git, indice, &seguidos, &nuevos, &en_base)?)
    };
    exigir_o_reemplazar(git, &cruzan, reemplazar)?;
    git_stash::restaurar_desde(git, &referencia, &seguidos)?;
    if let Some(tercero) = git_stash::no_seguidos(git, indice)? {
        git_stash::restaurar_desde(git, &tercero, &nuevos)?;
    }
    let preparados: Vec<String> = elegidos
        .iter()
        .filter(|a| !a.no_seguido && a.estado == "A")
        .map(|a| a.ruta.clone())
        .collect();
    git_stash::agregar(git, &preparados)?;

    if let Some((commit, asunto)) = rehecho {
        let anterior = git_stash::hash(git, indice)?;
        git_stash::almacenar(git, &commit, &asunto)?;
        // La entrada nueva quedó arriba: la anterior pasó a `indice + 1`.
        if git_stash::hash(git, indice + 1)? == anterior {
            git_stash::eliminar(git, indice + 1)?;
        }
    }
    Ok(())
}

/// Commit de stash igual a `stash@{indice}` pero sin `seguidos` ni `nuevos`, y
/// el asunto con que se guarda. Solo crea objetos: no toca el repo ni la lista.
fn stash_sin(
    git: &Git,
    indice: usize,
    seguidos: &[String],
    nuevos: &[String],
    en_base: &std::collections::HashMap<String, String>,
) -> Resultado<(String, String)> {
    let r = git_stash::referencia(indice);
    let vacio = || git_stash::crear_arbol(git, &Default::default());
    let base = git_stash::resolver(git, &format!("{r}^1"))?;
    let volver_a_base: Vec<(&str, Option<&str>)> = seguidos
        .iter()
        .map(|ruta| (ruta.as_str(), en_base.get(ruta).map(String::as_str)))
        .collect();

    let indice_c = format!("{r}^2");
    let arbol_indice = match git_stash::reescribir_arbol(
        git,
        Some(&format!("{indice_c}^{{tree}}")),
        &volver_a_base,
    )? {
        Some(arbol) => arbol,
        None => vacio()?,
    };
    let commit_indice = git_stash::crear_commit(
        git,
        &arbol_indice,
        &[&base],
        &git_stash::mensaje(git, &indice_c)?,
    )?;
    let mut padres = vec![base.clone(), commit_indice];
    if let Some(tercero) = git_stash::no_seguidos(git, indice)? {
        let quitar: Vec<(&str, Option<&str>)> = nuevos.iter().map(|r| (r.as_str(), None)).collect();
        if let Some(arbol) =
            git_stash::reescribir_arbol(git, Some(&format!("{tercero}^{{tree}}")), &quitar)?
        {
            padres.push(git_stash::crear_commit(
                git,
                &arbol,
                &[],
                &git_stash::mensaje(git, &tercero)?,
            )?);
        }
    }
    let arbol =
        match git_stash::reescribir_arbol(git, Some(&format!("{r}^{{tree}}")), &volver_a_base)? {
            Some(arbol) => arbol,
            None => vacio()?,
        };
    let padres: Vec<&str> = padres.iter().map(String::as_str).collect();
    let commit = git_stash::crear_commit(git, &arbol, &padres, &git_stash::mensaje(git, &r)?)?;
    Ok((commit, git_stash::asunto(git, indice)?))
}

/// Cambia el nombre de un stash. Git no tiene ese comando: se guarda el mismo
/// commit con el mensaje nuevo y se elimina la entrada anterior. El stash
/// renombrado queda al principio de la lista.
pub fn renombrar(git: &Git, indice: usize, nombre: &str) -> Resultado<()> {
    let nombre = limpiar_nombre(nombre)?;
    if nombre.is_empty() {
        return Err(dominio("nombre_invalido", "El nombre no puede estar vacío"));
    }
    exigir_existente(git, indice)?;
    let actual = git_stash::listar(git)?
        .into_iter()
        .find(|e| e.indice == indice)
        .ok_or_else(|| dominio("stash_inexistente", "Ese stash ya no existe"))?;
    let hash = git_stash::hash(git, indice)?;
    let mensaje = match &actual.rama {
        Some(rama) => format!("On {rama}: {nombre}"),
        None => nombre,
    };
    git_stash::almacenar(git, &hash, &mensaje)?;
    // La entrada nueva quedó arriba: la anterior pasó a `indice + 1`.
    let anterior = indice + 1;
    if git_stash::hash(git, anterior)? == hash {
        git_stash::eliminar(git, anterior)?;
    }
    Ok(())
}

/// Elimina un stash para siempre. La interfaz pide confirmación antes.
pub fn eliminar(git: &Git, indice: usize) -> Resultado<()> {
    exigir_existente(git, indice)?;
    git_stash::eliminar(git, indice)
}

/// Descarta los cambios locales de los archivos indicados.
///
/// - Archivos seguidos: vuelven al estado de HEAD (índice y árbol de trabajo).
/// - Archivos nuevos (sin seguimiento o agregados al índice): van a la Papelera.
/// - Archivos protegidos y rutas sin cambios: no se tocan y se informan en `omitidos`.
pub fn descartar(git: &Git, rutas: &[String]) -> Resultado<ResultadoDescarte> {
    if rutas.is_empty() || rutas.len() > MAX_RUTAS {
        return Err(dominio(
            "sin_cambios_marcados",
            "Marca al menos un archivo para descartar",
        ));
    }
    for r in rutas {
        validar_ruta(r)?;
    }
    let locales = git_stash::estado(git)?;
    let mut restaurar: Vec<String> = Vec::new();
    let mut sacar_del_indice: Vec<String> = Vec::new();
    let mut a_papelera: Vec<String> = Vec::new();
    let mut omitidos: Vec<String> = Vec::new();
    let mut vistos: HashSet<&str> = HashSet::new();

    for ruta in rutas {
        if !vistos.insert(ruta.as_str()) {
            continue;
        }
        let Some(e) = locales.iter().find(|e| &e.ruta == ruta) else {
            omitidos.push(ruta.clone());
            continue;
        };
        if es_protegido(nombre_de(ruta)) {
            omitidos.push(ruta.clone());
            continue;
        }
        if e.con_conflicto() {
            return Err(dominio(
                "conflicto",
                format!("«{ruta}» tiene conflictos sin resolver: resuélvelos antes de descartar"),
            ));
        }
        if e.sin_seguimiento() {
            a_papelera.push(ruta.clone());
        } else if matches!(e.x, 'A' | 'R' | 'C') {
            sacar_del_indice.push(ruta.clone());
            if e.y != 'D' {
                a_papelera.push(ruta.clone());
            }
            if e.x == 'R'
                && let Some(origen) = &e.origen
                && !es_protegido(nombre_de(origen))
            {
                restaurar.push(origen.clone());
            }
        } else {
            restaurar.push(ruta.clone());
        }
    }

    if restaurar.is_empty() && sacar_del_indice.is_empty() && a_papelera.is_empty() {
        return Err(dominio(
            "sin_cambios_marcados",
            "Ninguno de los archivos marcados tiene cambios que descartar",
        ));
    }
    git_stash::quitar_del_indice(git, &sacar_del_indice)?;
    git_stash::restaurar_desde_head(git, &restaurar)?;
    let mut enviados = 0;
    for ruta in &a_papelera {
        if git_stash::enviar_a_papelera(git, ruta)? {
            enviados += 1;
        } else {
            omitidos.push(ruta.clone());
        }
    }
    Ok(ResultadoDescarte {
        restaurados: restaurar.len(),
        a_papelera: enviados,
        omitidos,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::git::pruebas::repo_temporal;
    use std::fs;

    /// Guarda todos los cambios, como el diálogo cuando todo está marcado.
    fn guardar(git: &Git, nombre: &str, incluir_no_seguidos: bool) -> Resultado<()> {
        guardar_seleccion(git, nombre, incluir_no_seguidos, &[])
    }

    fn texto(git: &Git, archivo: &str) -> String {
        fs::read_to_string(git.carpeta().join(archivo)).unwrap()
    }

    #[test]
    fn guardar_sin_cambios_avisa_con_stash_vacio() {
        let (_t, git) = repo_temporal();
        let e = guardar(&git, "nada", true).unwrap_err();
        assert_eq!(e.codigo(), "stash_vacio");
    }

    #[test]
    fn guardar_solo_nuevos_sin_incluirlos_es_stash_vacio() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("nuevo.txt"), "x\n").unwrap();
        assert_eq!(
            guardar(&git, "n", false).unwrap_err().codigo(),
            "stash_vacio"
        );
        guardar(&git, "n", true).unwrap();
        assert!(!t.path().join("nuevo.txt").exists());
    }

    #[test]
    fn guardar_seleccion_solo_lleva_los_archivos_elegidos() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "cambio\n").unwrap();
        fs::write(t.path().join("nuevo.txt"), "n\n").unwrap();
        fs::write(t.path().join("otro.txt"), "o\n").unwrap();
        guardar_seleccion(
            &git,
            "parcial",
            true,
            &["README.md".to_string(), "nuevo.txt".to_string()],
        )
        .unwrap();
        let lista = listar(&git).unwrap();
        let mut rutas: Vec<_> = lista[0].archivos.iter().map(|a| a.ruta.as_str()).collect();
        rutas.sort();
        assert_eq!(rutas, ["README.md", "nuevo.txt"]);
        // Lo que no se eligió sigue en el árbol de trabajo.
        assert!(t.path().join("otro.txt").exists());
        assert!(!t.path().join("nuevo.txt").exists());
    }

    #[test]
    fn guardar_seleccion_rechaza_rutas_sin_cambios_o_que_parecen_opciones() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "cambio\n").unwrap();
        for ruta in ["no-existe.txt", "--all", "../fuera"] {
            let e = guardar_seleccion(&git, "x", true, &[ruta.to_string()]).unwrap_err();
            assert_eq!(e.codigo(), "sin_cambios_marcados", "{ruta}");
        }
        assert!(listar(&git).unwrap().is_empty());
    }

    #[test]
    fn rechaza_nombres_con_saltos_de_linea() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "x\n").unwrap();
        assert_eq!(
            guardar(&git, "a\nb", false).unwrap_err().codigo(),
            "nombre_invalido"
        );
    }

    #[test]
    fn un_nombre_que_parece_opcion_se_guarda_como_texto() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "x\n").unwrap();
        guardar(&git, "--keep-index", false).unwrap();
        let lista = listar(&git).unwrap();
        assert_eq!(lista[0].nombre, "--keep-index");
    }

    #[test]
    fn lista_con_archivos_y_marca_los_protegidos() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "x\n").unwrap();
        fs::write(t.path().join(".env.sonar"), "TOKEN=secreto\n").unwrap();
        guardar(&git, "con secreto", true).unwrap();
        let lista = listar(&git).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].referencia, "stash@{0}");
        let env = lista[0]
            .archivos
            .iter()
            .find(|a| a.ruta == ".env.sonar")
            .unwrap();
        assert!(env.protegido);
        let e = diff(&git, 0, ".env.sonar").unwrap_err();
        assert_eq!(e.codigo(), "protegido");
        let ok = diff(&git, 0, "README.md").unwrap();
        assert!(ok.texto.contains("+x"));
        assert!(!ok.texto.contains("secreto"));
    }

    #[test]
    fn el_diff_solo_acepta_archivos_del_stash() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "x\n").unwrap();
        guardar(&git, "a", false).unwrap();
        assert!(diff(&git, 0, "otro.txt").is_err());
        assert!(diff(&git, 0, "../x").is_err());
        assert_eq!(
            diff(&git, 5, "README.md").unwrap_err().codigo(),
            "stash_inexistente"
        );
    }

    #[test]
    fn recuperar_con_pop_quita_el_stash_y_con_apply_lo_mantiene() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "uno\n").unwrap();
        guardar(&git, "uno", false).unwrap();
        recuperar(&git, 0, true, false).unwrap();
        assert_eq!(texto(&git, "README.md"), "uno\n");
        assert_eq!(listar(&git).unwrap().len(), 1);
        git.ejecutar(&["checkout", "--", "README.md"]).unwrap();
        recuperar(&git, 0, false, false).unwrap();
        assert_eq!(texto(&git, "README.md"), "uno\n");
        assert!(listar(&git).unwrap().is_empty());
    }

    #[test]
    fn recuperar_avisa_si_hay_cambios_locales_en_los_mismos_archivos() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "del stash\n").unwrap();
        guardar(&git, "s", false).unwrap();
        fs::write(t.path().join("README.md"), "local\n").unwrap();
        let e = recuperar(&git, 0, false, false).unwrap_err();
        assert_eq!(e.codigo(), "cambios_locales");
        assert!(e.to_string().contains("README.md"));
        assert_eq!(texto(&git, "README.md"), "local\n", "no se tocó nada");
        assert_eq!(listar(&git).unwrap().len(), 1);
        recuperar(&git, 0, false, true).unwrap();
        assert_eq!(texto(&git, "README.md"), "del stash\n");
        assert!(listar(&git).unwrap().is_empty());
    }

    #[test]
    fn recuperar_reemplaza_tambien_cambios_preparados() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "del stash\n").unwrap();
        guardar(&git, "s", false).unwrap();
        fs::write(t.path().join("README.md"), "preparado\n").unwrap();
        git.ejecutar(&["add", "README.md"]).unwrap();
        recuperar(&git, 0, false, true).unwrap();
        assert_eq!(texto(&git, "README.md"), "del stash\n");
    }

    #[test]
    fn recuperar_conserva_los_archivos_nuevos() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("nuevo.txt"), "hola\n").unwrap();
        guardar(&git, "n", true).unwrap();
        recuperar(&git, 0, false, false).unwrap();
        assert_eq!(texto(&git, "nuevo.txt"), "hola\n");
    }

    #[test]
    fn un_conflicto_se_informa_y_el_stash_se_conserva() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "del stash\n").unwrap();
        guardar(&git, "s", false).unwrap();
        fs::write(t.path().join("README.md"), "otro commit\n").unwrap();
        git.ejecutar(&["commit", "-q", "-am", "feat: otro"])
            .unwrap();
        let e = recuperar(&git, 0, false, false).unwrap_err();
        assert_eq!(e.codigo(), "conflicto");
        assert_eq!(listar(&git).unwrap().len(), 1);
    }

    fn rutas(lista: &[&str]) -> Vec<String> {
        lista.iter().map(|r| (*r).to_string()).collect()
    }

    fn rutas_del_stash(git: &Git, indice: usize) -> Vec<String> {
        let mut rutas: Vec<_> = listar(git).unwrap()[indice]
            .archivos
            .iter()
            .map(|a| a.ruta.clone())
            .collect();
        rutas.sort();
        rutas
    }

    /// README.md y carpeta/a.txt modificados, nuevo.txt y otro.txt sin seguimiento.
    fn stash_de_cuatro() -> (tempfile::TempDir, Git) {
        let (t, git) = repo_temporal();
        fs::create_dir(t.path().join("carpeta")).unwrap();
        fs::write(t.path().join("carpeta/a.txt"), "original\n").unwrap();
        git.ejecutar(&["add", "."]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "feat: carpeta"])
            .unwrap();
        fs::write(t.path().join("README.md"), "del stash\n").unwrap();
        fs::write(t.path().join("carpeta/a.txt"), "cambiado\n").unwrap();
        fs::write(t.path().join("nuevo.txt"), "nuevo\n").unwrap();
        fs::write(t.path().join("otro.txt"), "otro\n").unwrap();
        guardar(&git, "cuatro", true).unwrap();
        (t, git)
    }

    #[test]
    fn la_lista_del_stash_trae_cifras_salvo_en_protegidos() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "uno\ndos\n").unwrap();
        fs::write(t.path().join("nuevo.txt"), "a\nb\nc\n").unwrap();
        fs::write(t.path().join(".env.sonar"), "TOKEN=x\n").unwrap();
        guardar(&git, "cifras", true).unwrap();
        let lista = listar(&git).unwrap();
        let cifra = |ruta: &str| {
            let a = lista[0].archivos.iter().find(|a| a.ruta == ruta).unwrap();
            a.agregadas.zip(a.quitadas)
        };
        assert_eq!(cifra("README.md"), Some((2, 1)));
        assert_eq!(cifra("nuevo.txt"), Some((3, 0)));
        assert_eq!(cifra(".env.sonar"), None);
    }

    #[test]
    fn recuperar_algunos_con_pop_deja_el_resto_en_el_stash() {
        let (t, git) = stash_de_cuatro();
        recuperar_archivos(&git, 0, &rutas(&["README.md", "nuevo.txt"]), false, false).unwrap();
        assert_eq!(texto(&git, "README.md"), "del stash\n");
        assert_eq!(texto(&git, "nuevo.txt"), "nuevo\n");
        assert_eq!(texto(&git, "carpeta/a.txt"), "original\n");
        assert!(!t.path().join("otro.txt").exists());
        // Igual que `pop`: lo recuperado queda como cambio sin preparar.
        let locales = git_stash::estado(&git).unwrap();
        assert!(
            locales
                .iter()
                .any(|e| e.ruta == "README.md" && e.x == ' ' && e.y == 'M')
        );

        let lista = listar(&git).unwrap();
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].nombre, "cuatro");
        assert_eq!(lista[0].rama.as_deref(), Some("main"));
        assert_eq!(rutas_del_stash(&git, 0), ["carpeta/a.txt", "otro.txt"]);

        // Lo que quedó se recupera después con el pop normal.
        recuperar(&git, 0, false, false).unwrap();
        assert_eq!(texto(&git, "carpeta/a.txt"), "cambiado\n");
        assert_eq!(texto(&git, "otro.txt"), "otro\n");
        assert!(listar(&git).unwrap().is_empty());
    }

    #[test]
    fn recuperar_algunos_y_mantener_no_cambia_el_stash() {
        let (_t, git) = stash_de_cuatro();
        let antes = git_stash::hash(&git, 0).unwrap();
        recuperar_archivos(&git, 0, &rutas(&["carpeta/a.txt"]), true, false).unwrap();
        assert_eq!(texto(&git, "carpeta/a.txt"), "cambiado\n");
        assert_eq!(texto(&git, "README.md"), "# prueba\n");
        assert_eq!(git_stash::hash(&git, 0).unwrap(), antes);
        assert_eq!(rutas_del_stash(&git, 0).len(), 4);
    }

    #[test]
    fn recuperar_algunos_conserva_altas_preparadas_y_bajas() {
        let (t, git) = preparar_descarte();
        fs::write(t.path().join("agregado.txt"), "alta\n").unwrap();
        git.ejecutar(&["add", "agregado.txt"]).unwrap();
        fs::remove_file(t.path().join("b.txt")).unwrap();
        fs::write(t.path().join("c.txt"), "queda\n").unwrap();
        guardar(&git, "altas y bajas", false).unwrap();
        recuperar_archivos(&git, 0, &rutas(&["agregado.txt", "b.txt"]), false, false).unwrap();
        let locales = git_stash::estado(&git).unwrap();
        assert!(
            locales
                .iter()
                .any(|e| e.ruta == "agregado.txt" && e.x == 'A')
        );
        assert!(locales.iter().any(|e| e.ruta == "b.txt" && e.y == 'D'));
        assert_eq!(texto(&git, "c.txt"), "original\n");
        assert_eq!(rutas_del_stash(&git, 0), ["c.txt"]);
    }

    #[test]
    fn recuperar_algunos_de_un_stash_que_no_es_el_primero() {
        let (t, git) = stash_de_cuatro();
        fs::write(t.path().join("README.md"), "segundo\n").unwrap();
        guardar(&git, "segundo", false).unwrap();
        // `cuatro` está ahora en el índice 1.
        recuperar_archivos(&git, 1, &rutas(&["otro.txt"]), false, false).unwrap();
        let lista = listar(&git).unwrap();
        assert_eq!(lista.len(), 2);
        let cuatro = lista.iter().find(|s| s.nombre == "cuatro").unwrap();
        assert_eq!(cuatro.archivos.len(), 3);
        assert!(lista.iter().any(|s| s.nombre == "segundo"));
        assert_eq!(texto(&git, "otro.txt"), "otro\n");
    }

    #[test]
    fn recuperar_algunos_avisa_de_cambios_locales_y_puede_reemplazarlos() {
        let (_t, git) = stash_de_cuatro();
        fs::write(git.carpeta().join("README.md"), "local\n").unwrap();
        let e = recuperar_archivos(&git, 0, &rutas(&["README.md"]), false, false).unwrap_err();
        assert_eq!(e.codigo(), "cambios_locales");
        assert_eq!(texto(&git, "README.md"), "local\n");
        assert_eq!(rutas_del_stash(&git, 0).len(), 4);
        recuperar_archivos(&git, 0, &rutas(&["README.md"]), false, true).unwrap();
        assert_eq!(texto(&git, "README.md"), "del stash\n");
        assert_eq!(rutas_del_stash(&git, 0).len(), 3);
    }

    #[test]
    fn recuperar_algunos_no_pisa_lo_que_cambio_en_la_rama() {
        let (t, git) = stash_de_cuatro();
        fs::write(t.path().join("README.md"), "otro commit\n").unwrap();
        git.ejecutar(&["commit", "-q", "-am", "feat: otro"])
            .unwrap();
        fs::write(t.path().join("otro.txt"), "versionado\n").unwrap();
        git.ejecutar(&["add", "otro.txt"]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "feat: otro.txt"])
            .unwrap();
        for ruta in ["README.md", "otro.txt"] {
            let e = recuperar_archivos(&git, 0, &rutas(&[ruta]), false, true).unwrap_err();
            assert_eq!(e.codigo(), "conflicto", "{ruta}");
            assert!(e.to_string().contains(ruta));
        }
        assert_eq!(texto(&git, "README.md"), "otro commit\n");
        assert_eq!(texto(&git, "otro.txt"), "versionado\n");
        assert_eq!(rutas_del_stash(&git, 0).len(), 4);
    }

    #[test]
    fn recuperar_algunos_valida_las_rutas_y_con_todas_es_el_pop_normal() {
        let (_t, git) = stash_de_cuatro();
        for mala in [&["no-esta.txt"][..], &["../fuera"], &["--all"], &[]] {
            assert!(
                recuperar_archivos(&git, 0, &rutas(mala), false, false).is_err(),
                "{mala:?}"
            );
        }
        assert_eq!(rutas_del_stash(&git, 0).len(), 4);
        assert_eq!(
            recuperar_archivos(&git, 3, &rutas(&["README.md"]), false, false)
                .unwrap_err()
                .codigo(),
            "stash_inexistente"
        );
        let todas = rutas(&["README.md", "carpeta/a.txt", "nuevo.txt", "otro.txt"]);
        recuperar_archivos(&git, 0, &todas, false, false).unwrap();
        assert!(listar(&git).unwrap().is_empty());
        assert_eq!(texto(&git, "otro.txt"), "otro\n");
    }

    #[test]
    fn renombra_sin_perder_el_contenido() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "a\n").unwrap();
        guardar(&git, "primero", false).unwrap();
        fs::write(t.path().join("README.md"), "b\n").unwrap();
        guardar(&git, "segundo", false).unwrap();
        // `primero` está en el índice 1.
        renombrar(&git, 1, "nuevo nombre").unwrap();
        let lista = listar(&git).unwrap();
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].nombre, "nuevo nombre");
        assert_eq!(lista[0].rama.as_deref(), Some("main"));
        assert_eq!(lista[1].nombre, "segundo");
        let d = diff(&git, 0, "README.md").unwrap();
        assert!(d.texto.contains("+a"));
        assert_eq!(
            renombrar(&git, 0, "  ").unwrap_err().codigo(),
            "nombre_invalido"
        );
    }

    #[test]
    fn elimina_un_stash_y_falla_si_no_existe() {
        let (t, git) = repo_temporal();
        fs::write(t.path().join("README.md"), "a\n").unwrap();
        guardar(&git, "x", false).unwrap();
        eliminar(&git, 0).unwrap();
        assert!(listar(&git).unwrap().is_empty());
        assert_eq!(eliminar(&git, 0).unwrap_err().codigo(), "stash_inexistente");
    }

    fn preparar_descarte() -> (tempfile::TempDir, Git) {
        let (t, git) = repo_temporal();
        for n in ["a.txt", "b.txt", "c.txt"] {
            fs::write(t.path().join(n), "original\n").unwrap();
        }
        git.ejecutar(&["add", "."]).unwrap();
        git.ejecutar(&["commit", "-q", "-m", "feat: archivos"])
            .unwrap();
        (t, git)
    }

    #[test]
    fn descartar_devuelve_lo_marcado_a_head_y_no_toca_lo_demas() {
        let (t, git) = preparar_descarte();
        fs::write(t.path().join("a.txt"), "cambiado\n").unwrap();
        fs::write(t.path().join("b.txt"), "cambiado\n").unwrap();
        fs::write(t.path().join("c.txt"), "cambiado\n").unwrap();
        git.ejecutar(&["add", "b.txt"]).unwrap();
        let r = descartar(&git, &["a.txt".into(), "b.txt".into()]).unwrap();
        assert_eq!(r.restaurados, 2);
        assert_eq!(texto(&git, "a.txt"), "original\n");
        assert_eq!(texto(&git, "b.txt"), "original\n");
        assert_eq!(texto(&git, "c.txt"), "cambiado\n", "c.txt no se marcó");
        let estado = git_stash::estado(&git).unwrap();
        assert_eq!(estado.len(), 1);
        assert_eq!(estado[0].ruta, "c.txt");
    }

    #[test]
    fn descartar_recupera_un_archivo_borrado() {
        let (t, git) = preparar_descarte();
        fs::remove_file(t.path().join("a.txt")).unwrap();
        descartar(&git, &["a.txt".into()]).unwrap();
        assert_eq!(texto(&git, "a.txt"), "original\n");
    }

    #[test]
    fn descartar_un_archivo_nuevo_lo_manda_a_la_papelera_sin_clean() {
        let (t, git) = preparar_descarte();
        fs::write(t.path().join("solo-para-la-papelera-argos-i.txt"), "x\n").unwrap();
        fs::write(t.path().join("otro-nuevo.txt"), "y\n").unwrap();
        git.ejecutar(&["add", "otro-nuevo.txt"]).unwrap();
        let r = descartar(
            &git,
            &[
                "solo-para-la-papelera-argos-i.txt".into(),
                "otro-nuevo.txt".into(),
            ],
        )
        .unwrap();
        assert_eq!(r.a_papelera, 2);
        assert!(!t.path().join("solo-para-la-papelera-argos-i.txt").exists());
        assert!(!t.path().join("otro-nuevo.txt").exists());
        assert!(git_stash::estado(&git).unwrap().is_empty());
    }

    #[test]
    fn descartar_un_renombre_devuelve_el_nombre_original() {
        let (t, git) = preparar_descarte();
        git.ejecutar(&["mv", "a.txt", "z.txt"]).unwrap();
        descartar(&git, &["z.txt".into()]).unwrap();
        assert_eq!(texto(&git, "a.txt"), "original\n");
        assert!(!t.path().join("z.txt").exists());
    }

    #[test]
    fn descartar_no_toca_archivos_protegidos_ni_rutas_sin_cambios() {
        let (t, git) = preparar_descarte();
        fs::write(t.path().join(".env.sonar"), "TOKEN=secreto\n").unwrap();
        fs::write(t.path().join("a.txt"), "cambiado\n").unwrap();
        let r = descartar(&git, &[".env.sonar".into(), "b.txt".into(), "a.txt".into()]).unwrap();
        assert_eq!(r.restaurados, 1);
        assert_eq!(
            r.omitidos,
            vec![".env.sonar".to_string(), "b.txt".to_string()]
        );
        assert!(t.path().join(".env.sonar").exists());
    }

    #[test]
    fn descartar_valida_las_rutas() {
        let (_t, git) = preparar_descarte();
        for mala in ["../fuera", "/etc/hosts", "", "a/../../b"] {
            assert!(descartar(&git, &[mala.into()]).is_err(), "{mala}");
        }
        assert_eq!(
            descartar(&git, &[]).unwrap_err().codigo(),
            "sin_cambios_marcados"
        );
        assert_eq!(
            descartar(&git, &["a.txt".into()]).unwrap_err().codigo(),
            "sin_cambios_marcados"
        );
    }

    #[test]
    fn una_ruta_con_forma_de_patron_se_trata_como_literal() {
        let (t, git) = preparar_descarte();
        fs::write(t.path().join("a.txt"), "cambiado\n").unwrap();
        let e = descartar(&git, &[":(glob)*.txt".into()]).unwrap_err();
        assert_eq!(e.codigo(), "sin_cambios_marcados");
        assert_eq!(texto(&git, "a.txt"), "cambiado\n");
    }
}
