//! O tamanho de um monitor, tirado do EDID: a ficha que o próprio monitor
//! entrega ao computador. O Windows a guarda no registro.

use windows_registry::LOCAL_MACHINE;

/// Largura e altura da imagem, em centímetros, nestes dois bytes do EDID.
const LARGURA_CM: usize = 21;
const ALTURA_CM: usize = 22;
/// Como todo EDID começa.
const COMECO: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
/// Centímetros numa polegada.
const CM_POR_POLEGADA: f32 = 2.54;

/// A chave do registro onde fica a ficha do monitor de caminho `id`, que é
/// como `\\?\DISPLAY#GSM5B7F#5&1a2b&0&UID4352#{…}`.
fn chave_do_registro(id: &str) -> Option<String> {
    let mut partes = id.split('#');
    if !partes.next()?.to_ascii_uppercase().ends_with("DISPLAY") {
        return None;
    }
    let (modelo, lugar) = (partes.next()?, partes.next()?);
    Some(format!(
        r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{modelo}\{lugar}\Device Parameters"
    ))
}

/// A diagonal em polegadas que a ficha diz, arredondada. `None` se a ficha não
/// diz, como nos projetores.
fn diagonal(edid: &[u8]) -> Option<u32> {
    if !edid.starts_with(&COMECO) {
        return None;
    }
    let (largura, altura) = (*edid.get(LARGURA_CM)?, *edid.get(ALTURA_CM)?);
    // Com um dos dois em zero, o outro é uma proporção, e não um tamanho.
    if largura == 0 || altura == 0 {
        return None;
    }
    let diagonal = f32::from(largura).hypot(f32::from(altura)) / CM_POR_POLEGADA;
    Some(diagonal.round() as u32)
}

/// A diagonal do monitor de caminho `id`, em polegadas.
pub(crate) fn polegadas(id: &str) -> Option<u32> {
    let edid = LOCAL_MACHINE
        .open(chave_do_registro(id)?)
        .and_then(|chave| chave.get_bytes("EDID"))
        .ok()?;
    diagonal(&edid)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ficha(largura: u8, altura: u8) -> Vec<u8> {
        let mut edid = vec![0; 128];
        edid[..8].copy_from_slice(&COMECO);
        edid[LARGURA_CM] = largura;
        edid[ALTURA_CM] = altura;
        edid
    }

    #[test]
    fn a_diagonal_sai_da_largura_e_da_altura() {
        assert_eq!(diagonal(&ficha(60, 34)), Some(27));
        assert_eq!(diagonal(&ficha(144, 81)), Some(65));
    }

    #[test]
    fn ficha_sem_tamanho_cortada_ou_estranha_nao_diz_nada() {
        assert_eq!(diagonal(&ficha(0, 34)), None);
        assert_eq!(diagonal(&ficha(79, 0)), None);
        assert_eq!(diagonal(&ficha(60, 34)[..20]), None);
        assert_eq!(diagonal(&[1; 128]), None);
        assert_eq!(diagonal(&[]), None);
    }

    #[test]
    fn a_chave_sai_do_caminho_do_monitor() {
        assert_eq!(
            chave_do_registro(r"\\?\DISPLAY#ABC1234#5&1&0&UID1#{guid}").as_deref(),
            Some(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\ABC1234\5&1&0&UID1\Device Parameters")
        );
        assert_eq!(chave_do_registro(r"\\?\USB#ABC#1#{guid}"), None);
        assert_eq!(chave_do_registro(""), None);
    }
}
