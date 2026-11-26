# Ilustraciones de sensores

PNG originales de este proyecto, creados con formas geométricas. No son
fotografías ni material de terceros.

- **Licencia:** CC0-1.0 (dominio público). Puedes usarlas, modificarlas y
  redistribuirlas sin atribución.
- **Fuente editable:** `src/*.svg`.
- **Regenerar:**

  ```bash
  python3 scripts/generate-sensor-icons.py
  ```

  Requiere `rsvg-convert` (`librsvg2-bin` en Debian/Ubuntu, `librsvg` en Arch).

La app embebe los PNG con `include_bytes!`; si editas un SVG, vuelve a ejecutar
el script para actualizar el PNG correspondiente.
