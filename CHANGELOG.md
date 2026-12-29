# Cambios

## 2.0.6

- Publicar una rama y subir commits muestran una confirmación centrada con el repositorio, la rama local y el destino remoto.

## 2.0.5

- Configuración de Git desde el engranaje de las pestañas, la paleta y los errores de Pipelines y Pull Requests.
- Detección del proveedor por repositorio, prueba de acceso, gestión del PAT mediante el SDK y reglas por workspace.

## 2.0.4

- Casillas de 14 px y filas compactas en Cambios locales.

## 2.0.3

- Cambios locales e Historial conservan su estado por pestaña al alternar repositorios abiertos.

## 2.0.2

- La clonación está disponible desde «Todos los repos».

## 2.0.1

- Pull Requests y Pipelines se navegan desde la barra lateral de Git.
- Git abre la terminal integrada de Argos Core en la carpeta del repositorio.
- Se retira la clonación desde el módulo Git.

## 2.0.0

- Repos deja de estar integrado en Core y pasa a la API 2: elemento `<argos-repos>` y sidecar propio.
- Conserva los repos registrados, los ajustes por workspace y los tokens de Azure DevOps y GitHub.
- Solo trabaja con el workspace activo. Ya no tiene ventana desacoplada: Core 0.3 no desacopla módulos de la API 2.
- Las pruebas de Rust pasan en el repo del módulo. Las de Angular siguen en el historial de Core y no se han portado.
