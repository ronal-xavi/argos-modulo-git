# Git (Repos)

Módulo de Argos Core (`argos.repos`): cambios y commits, historial, ramas, sincronización, stash, clonación, pull requests y pipelines de Azure DevOps y GitHub.

El identificador sigue siendo `argos.repos` para conservar la instalación, los repos registrados y los tokens guardados. Hasta Core 0.2 venía integrado.

## Estructura

| Ruta | Contenido |
| --- | --- |
| `argos.json` | Manifiesto: interfaz, backend, barra lateral y permisos |
| `ui/` | Interfaz Angular compilada como elemento `<argos-repos>` |
| `ui/src/app/features/repos/` | El código de Repos, igual que en Core |
| `backend/src/commands/` | Los comandos que tenía Core. Cada archivo termina con un módulo `rpc` generado |
| `backend/scripts/generar-rpc.py` | Regenera los módulos `rpc` y `metodos.rs` desde las firmas de los comandos |
| `backend/src/tauri.rs` | Lo mínimo de Tauri que usan los comandos (`State`, `async_runtime`, abrir URL, emitir) |

Ejecuta `python3 scripts/generar-rpc.py` dentro de `backend/` después de cambiar la firma de un comando.

## Datos y permisos

- Los repos registrados están en `~/.argos-core/datos/argos.repos/repos.json`. El módulo solo carga los del workspace activo y conserva los demás al guardar.
- Los ajustes de Git por workspace y los tokens se editan en Configuración de Core. El módulo lee el token con `argos/secreto.leer`; Core lo busca con la clave de siempre (`azure:<org>` o `github:<cuenta>`).
- `workspace.write` hace falta para commit, ramas, fetch, pull, push, stash, descartar y clonar. Al migrar desde Core 0.2 se concede en los workspaces donde Repos estaba activo.
- Los selectores de carpeta (clonar, agregar repo) usan el panel de macOS vía `osascript`.

## Compilar y empaquetar

```sh
npm install
npm run preparar
npm run build
npm run empaquetar
```

## Publicar

1. Sube la versión en `argos.json` y `backend/Cargo.toml`, y anota el cambio en `CHANGELOG.md`.
2. Empaqueta y crea el release: `gh release create v<versión> dist/*.argos`.
3. En `argos-catalogo`, añade la versión a `modulos/argos.repos.json` y ejecuta `npm run generar`.
