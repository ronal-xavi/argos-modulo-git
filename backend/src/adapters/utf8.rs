//! Texto que llega por trozos (la salida de un proceso): un carácter UTF-8 puede
//! quedar partido entre dos trozos y no debe mostrarse roto.

/// Guarda los bytes de un carácter UTF-8 que quedó a medias entre trozos.
#[derive(Debug, Default)]
pub struct Utf8Partido {
    pendiente: Vec<u8>,
}

impl Utf8Partido {
    /// Suma el trozo y devuelve el texto que ya se puede mostrar.
    pub fn agregar(&mut self, trozo: &[u8]) -> String {
        self.pendiente.extend_from_slice(trozo);
        let hasta = match std::str::from_utf8(&self.pendiente) {
            Ok(_) => self.pendiente.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => self.pendiente.len(),
        };
        let resto = self.pendiente.split_off(hasta);
        let texto = String::from_utf8_lossy(&self.pendiente).into_owned();
        self.pendiente = resto;
        texto
    }

    /// Lo que quedó a medias al cerrar el flujo.
    pub fn cerrar(&mut self) -> String {
        let texto = String::from_utf8_lossy(&self.pendiente).into_owned();
        self.pendiente.clear();
        texto
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_caracter_partido_entre_trozos_no_se_rompe() {
        let mut partido = Utf8Partido::default();
        let n = "ñ".as_bytes();
        assert_eq!(partido.agregar(&[b'a', n[0]]), "a");
        assert_eq!(partido.agregar(&[n[1], b'b']), "ñb");
        assert_eq!(partido.cerrar(), "");
    }
}
