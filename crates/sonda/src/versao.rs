//! Subcomando `versao`: lê o relatório de configuração 0x20 e mostra o que o
//! núcleo entendeu, incluindo o modo de vibração indicado para o controle.

use ds_nucleo::versao::{self, Versao};

use crate::dispositivo;
use crate::falha::Falha;
use crate::formato;

/// Subcomando `versao`.
pub(crate) fn executar(indice: Option<usize>) -> Result<(), Falha> {
    let controle = dispositivo::abrir(indice)?;
    let (devolvidos, dados) = controle
        .ler_configuracao(versao::ID_DO_RELATORIO, versao::TAMANHO)
        .map_err(|e| Falha::comunicacao(format!("a leitura do relatório de versão falhou: {e}")))?;
    println!(
        "relatório de versão (0x{:02X}): buffer de {} bytes, hidapi devolveu {devolvidos}:",
        versao::ID_DO_RELATORIO,
        dados.len()
    );
    formato::imprimir_hex("    ", &dados, dados.len());

    let v = Versao::interpretar(&dados, controle.transporte).map_err(|e| {
        Falha::conferencia(format!("o núcleo recusou o relatório de versão: {e:?}"))
    })?;
    println!("Versao::interpretar: ok ({:?})", controle.transporte);
    println!(
        "  firmware gerado em: {} {}",
        String::from_utf8_lossy(&v.data_do_firmware),
        String::from_utf8_lossy(&v.hora_do_firmware)
    );
    println!("  versão do hardware: 0x{:08X}", v.hardware);
    println!("  versão do firmware: 0x{:08X}", v.firmware);
    println!(
        "  versão de recursos: 0x{:02X}{:02X} (parte maior {}, parte menor {})",
        v.recursos.maior, v.recursos.menor, v.recursos.maior, v.recursos.menor
    );
    println!(
        "  modo de vibração indicado: {:?} (V2 a partir da versão de recursos 2.21, ou no DualSense Edge)",
        v.vibracao_indicada(controle.id_do_produto)
    );
    Ok(())
}
