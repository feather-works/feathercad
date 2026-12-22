//! O teclado, as abas e a recuperação pelo caminho das mensagens, sem janela.

use super::*;
use pelicano::App as _;

fn app() -> App {
    arquivos::pasta_de_teste();
    let mut a = App::novo(Vec::new()).0;
    let d = a.doc_novo();
    a.acrescentar(d);
    a
}

/// Uma tecla de letra com o foco no campo: o campo publica o texto inteiro.
fn digitar(a: &mut App, texto: &str) {
    for c in texto.chars() {
        let s = format!("{}{c}", a.comando);
        let _ = a.update(Msg::Digitando(s));
    }
}

/// O Esc como o pelicano o entrega: com foco no campo, só `on_window_event`; sem foco, `on_unhandled_event` antes.
fn esc(a: &mut App, campo_com_foco: bool) {
    let ev = Event::Key { key: Key::Named(NamedKey::Escape), text: None, modifiers: Modifiers::empty(), pressed: true };
    if !campo_com_foco {
        let m = a.on_unhandled_event(WindowId::MAIN, &ev).unwrap();
        let _ = a.update(m);
    }
    if let Some(m) = a.on_window_event(WindowId::MAIN, &ev) {
        let _ = a.update(m);
    }
}

fn ferramenta(a: &App) -> String {
    a.doc().unwrap().estado.ferramenta.clone()
}

fn linha(a: &mut App, y: &str) {
    for t in ["LINHA".to_string(), format!("0;{y}"), format!("4;{y}"), String::new()] {
        let _ = a.update(Msg::Digitando(t));
        let _ = a.update(Msg::Enviar);
    }
}

#[test]
fn um_esc_com_o_foco_na_linha_de_comando_cancela_e_limpa() {
    let mut a = app();
    digitar(&mut a, "L");
    let _ = a.update(Msg::Enviar);
    assert_eq!(ferramenta(&a), "linha");
    digitar(&mut a, "12");
    esc(&mut a, true);
    assert_eq!((ferramenta(&a).as_str(), a.comando.as_str()), ("nenhuma", ""));
}

#[test]
fn um_esc_sem_foco_vale_uma_vez_so() {
    let mut a = app();
    linha(&mut a, "0");
    digitar(&mut a, "PL");
    let _ = a.update(Msg::Enviar);
    let antes = a.doc().unwrap().estado.historico.len();
    esc(&mut a, false);
    assert_eq!(ferramenta(&a), "nenhuma");
    assert!(a.doc().unwrap().estado.historico.len() <= antes + 1);
}

#[test]
fn espaco_confirma_o_comando_e_o_ponto_e_repete() {
    let mut a = app();
    digitar(&mut a, "L ");
    assert_eq!((ferramenta(&a).as_str(), a.comando.as_str()), ("linha", ""));
    digitar(&mut a, "0;0 4; 0 ");
    assert_eq!(a.doc_mut().unwrap().motor.ponte.documento_mut().entidades().len(), 1, "o espaço depois do `;` é da coordenada");
    digitar(&mut a, " ");
    assert_eq!(ferramenta(&a), "nenhuma");
    digitar(&mut a, " ");
    assert_eq!(ferramenta(&a), "linha", "espaço vazio repete, como o Enter");
}

#[test]
fn recuperado_volta_sem_arquivo_por_salvar_e_o_salvo_nao_tem_copia() {
    let mut a = app();
    linha(&mut a, "0");
    let copias = a.a_copiar();
    assert_eq!(copias.len(), 1);
    let bytes = feathercad_io::gravar(&copias[0].doc, feathercad_io::Formato::Fcdz).unwrap().bytes;
    a.copiado(recuperacao::Gravadas { certas: vec![(copias[0].id, copias[0].versao)], erro: None });
    assert!(a.a_copiar().is_empty(), "não mudou: não copia de novo");
    linha(&mut a, "1");
    assert_eq!(a.a_copiar().len(), 1);

    let mut b = app();
    b.docs.clear();
    let queda = arquivos::pasta_de_teste().join("recuperacao/1-1");
    std::fs::create_dir_all(&queda).unwrap();
    std::fs::write(queda.join("1-casa.dxf.fcdz"), bytes).unwrap();
    std::fs::write(queda.join("2-ruim.fcdz"), b"estragada").unwrap();
    b.receber_recuperados(vec![("casa.dxf".into(), queda.join("1-casa.dxf.fcdz")), ("ruim".into(), queda.join("2-ruim.fcdz"))]);
    let guardada = queda.with_file_name("nao-abriram").join("1-1-2-ruim.fcdz");
    assert_eq!(std::fs::read(guardada).unwrap(), b"estragada", "a que não abre não se apaga");
    assert_eq!(b.docs.len(), 1);
    let d = &b.docs[0];
    assert!(d.estado.sujo && d.estado.arquivo.is_none());
    assert_eq!(d.nome(), "casa (recuperado)");
    assert_eq!(b.avisos.len(), 2, "o que voltou e o que não abriu: {:?}", b.avisos);
    assert_eq!(b.a_copiar().len(), 1, "ganha cópia nova");
    // Salvou: a cópia deixa de valer.
    let id = b.docs[0].id;
    b.copias.insert(id, 1);
    let _ = b.gravar_em(0, arquivos::pasta_de_teste().join("recuperado.dxf"), Formato::Dxf);
    b.limpar_copias();
    assert!(b.copias.is_empty() && b.recuperados.is_empty() && b.a_copiar().is_empty());
}

#[test]
fn falha_da_copia_avisa_uma_vez() {
    let mut a = app();
    let falha = || recuperacao::Gravadas { certas: Vec::new(), erro: Some("disco cheio".into()) };
    a.copiado(falha());
    a.copiado(falha());
    assert_eq!(a.avisos.len(), 1);
}
