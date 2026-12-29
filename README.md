# Git (Repos)

Módulo de Argos Core (`argos.repos`): cambios y commits, historial, ramas, sincronización, stash, clonación, pull requests y pipelines de Azure DevOps y GitHub.

El identificador sigue siendo `argos.repos` para conservar la instalación, los repos registrados y los tokens guardados. Hasta Core 0.2 venía integrado.

## Configurar el proveedor

Abre un repositorio y pulsa el engranaje a la derecha de las pestañas de Git o busca **Git · Configurar proveedor y credenciales** en la paleta. El diálogo pertenece al módulo.

1. Elige **Automático** para detectar Azure DevOps o GitHub a partir de `origin` en cada repositorio. Las configuraciones manuales existentes se conservan.
2. Comprueba la organización, el proyecto y el repositorio detectados. Introduce el PAT o deja el campo vacío para usar el que ya guardaste.
3. **Probar conexión** consulta el repositorio sin guardar cambios. El acceso a los pipelines y a las solicitudes de cambio depende de los permisos del token.
4. Pulsa **Guardar**. El proveedor y las reglas de ramas y commits se aplican al workspace. Los tokens se comparten entre los repositorios de la misma organización o cuenta.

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
- Los ajustes se guardan en `~/.argos-core/datos/argos.repos/config_workspace.sqlite`. Azure DevOps comparte un PAT por organización entre el catálogo, la clonación HTTPS, Pipelines y Pull Requests. Core lo guarda en `~/.argos-core/datos/argos.repos/tokens-azure.json` con permisos 0600, sin cifrado. GitHub usa el llavero de macOS.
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
