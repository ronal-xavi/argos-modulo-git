# Cambios

## 2.0.0

- Repos deja de estar integrado en Core y pasa a la API 2: elemento `<argos-repos>` y sidecar propio.
- Conserva los repos registrados, los ajustes por workspace y los tokens de Azure DevOps y GitHub.
- Solo trabaja con el workspace activo. Ya no tiene ventana desacoplada: Core 0.3 no desacopla módulos de la API 2.
- Las pruebas de Rust pasan en el repo del módulo. Las de Angular siguen en el historial de Core y no se han portado.
