//! Mostra os monitores e as saídas de som, e diz o que daria para trocar.
//! **Não troca nada.**
//!
//! ```text
//! cargo run -p ds-monitores --example olhar
//! ```

#[cfg(windows)]
fn main() -> Result<(), ds_monitores::Erro> {
    use ds_monitores::{Retrato, conferir, som, telas};

    let telas = telas()?;
    for (i, tela) in telas.iter().enumerate() {
        println!(
            "monitor {i}: {:?}, {:?} pol., {:?}, imagem {}, principal {}, espelhada {}, modo {:?}, {} modos, HDR {:?}",
            tela.nome,
            tela.polegadas,
            tela.ligacao,
            tela.ativa,
            tela.principal,
            tela.espelhada,
            tela.modo,
            tela.modos.len(),
            tela.hdr,
        );
        println!("  só ele: {:?}", conferir(&[&tela.id], false));
    }
    if let [a, b, ..] = telas.as_slice() {
        println!("lado a lado: {:?}", conferir(&[&a.id, &b.id], false));
        println!("imagem igual: {:?}", conferir(&[&a.id, &b.id], true));
    }

    let padrao = som::Padrao::de_agora()?;
    for (i, saida) in som::saidas()?.iter().enumerate() {
        println!(
            "som {i}: {:?} ({:?}), de vídeo {}, padrão {}",
            saida.descricao,
            saida.nome,
            saida.de_video,
            padrao.principal() == Some(saida.id.as_str()),
        );
    }
    println!("troca de som: {:?}", som::conferir_a_troca());

    let retrato = Retrato::de_agora()?;
    let texto = retrato.para_texto();
    let igual = Retrato::de_texto(&texto).is_ok_and(|volta| volta.para_texto() == texto);
    println!(
        "retrato: {} monitor(es), {} bytes, ida e volta {igual}",
        retrato.acesos().len(),
        texto.len()
    );
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
