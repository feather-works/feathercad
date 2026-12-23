//! O teclado, as abas e a recuperação pelo caminho das mensagens, sem janela.

use super::*;
use pelicano::App as _;

fn app() -> App {
    arquivos::pasta_de_teste();
    let mut a = App::novo(Vec::new()).0;
    a.opiniao = None; // a conta de aberturas é a mesma para todos os testes: numa delas a pergunta aparece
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
    let s = t("idioma.separadorDeCoordenadas");
    for t in ["LINE".to_string(), format!("0{s}{y}"), format!("4{s}{y}"), String::new()] {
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
    assert_eq!(d.nome(), format!("casa {}", t("recuperacao.marca")));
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

/// Passa um evento pela tela de verdade, como a janela: a árvore primeiro, o app depois.
fn na_tela(a: &mut App, st: &mut pelicano::States, cursor: Point, ev: Event) {
    let (tema, tamanho) = (a.theme(), a.tamanho_janela);
    let mut r = pelicano::Renderer::new();
    r.begin(tamanho, 1.0, tema.background);
    let (mut msgs, mut cmds, mut area) = (Vec::new(), Vec::new(), pelicano::MemoryClipboard::default());
    let pegou = {
        let el = a.view_window(WindowId::MAIN);
        let no = pelicano::layout(&el, tamanho, &mut r, st, &tema);
        let mut cx = pelicano::EventCx { renderer: &mut r, states: st, cursor: Some(cursor), messages: &mut msgs, window: &mut cmds, redraw: false, clipboard: &mut area };
        pelicano::dispatch(&el, &no, &ev, &mut cx)
    };
    if pegou == pelicano::Captured::No {
        msgs.extend(a.on_unhandled_event(WindowId::MAIN, &ev));
    }
    msgs.extend(a.on_window_event(WindowId::MAIN, &ev));
    for m in msgs {
        let _ = a.update(m);
    }
}

#[test]
fn com_dialogo_aberto_a_tecla_e_dele_e_nao_da_linha_de_comando() {
    let mut a = app();
    let mut st = pelicano::States::default();
    // Na janela de 1360 × 860 o campo fica logo acima do rodapé.
    let campo = Point::new(600.0, 860.0 - 60.0);
    na_tela(&mut a, &mut st, campo, Event::MousePressed(pelicano::MouseButton::Left));
    let tecla = |c: &str| Event::Key { key: Key::Character(c.into()), text: Some(c.into()), modifiers: Modifiers::empty(), pressed: true };
    na_tela(&mut a, &mut st, campo, tecla("7"));
    assert_eq!(a.comando, "7", "o foco está no campo");
    let _ = a.update(Msg::PedirNovo);
    na_tela(&mut a, &mut st, campo, tecla("3"));
    assert_eq!(a.comando, "7", "a tecla não caiu atrás do diálogo");
    let _ = a.update(Msg::Caixa(MsgCaixa::Fechar));
    na_tela(&mut a, &mut st, campo, tecla("5"));
    assert_eq!(a.comando, "75", "fechou o diálogo: o campo volta a valer");
}

#[test]
fn a_faixa_cabe_na_janela_e_o_painel_recolhido_abre_embaixo_do_botao() {
    let mut a = app();
    let mut st = pelicano::States::default();
    let clicar = |a: &mut App, st: &mut pelicano::States, p: Point| {
        na_tela(a, st, p, Event::MousePressed(pelicano::MouseButton::Left));
        na_tela(a, st, p, Event::MouseReleased(pelicano::MouseButton::Left));
    };
    for largura in [800.0, 1024.0, 1366.0, 1920.0, 3840.0] {
        let _ = a.update(Msg::Tamanho(Size::new(largura, 700.0)));
        for aba in 0..crate::faixa::ABAS.len() {
            let _ = a.update(Msg::Faixa(Pedido::Aba(aba)));
            na_tela(&mut a, &mut st, Point::new(300.0, 400.0), Event::CursorMoved(Point::new(300.0, 400.0)));
            let l = a.lugares_faixa.borrow();
            assert_eq!(l.len(), crate::faixa::ABAS[aba].paineis.len());
            let fim = l.last().unwrap();
            assert!(fim.x + fim.width <= largura, "aba {aba} em {largura}: vai até {}", fim.x + fim.width);
        }
    }
    let _ = a.update(Msg::Tamanho(Size::new(800.0, 700.0)));
    let _ = a.update(Msg::Faixa(Pedido::Aba(0)));
    na_tela(&mut a, &mut st, Point::new(300.0, 400.0), Event::CursorMoved(Point::new(300.0, 400.0)));
    let modificar = a.lugares_faixa.borrow()[1];
    let meio = Point::new(modificar.x + modificar.width / 2.0, modificar.y + modificar.height / 2.0);
    clicar(&mut a, &mut st, meio);
    assert_eq!(a.painel_faixa, Some(1));
    clicar(&mut a, &mut st, Point::new(modificar.x + 30.0, modificar.y + modificar.height + 14.0));
    assert_eq!((ferramenta(&a).as_str(), a.painel_faixa), ("mover", None), "o botão de dentro age e o painel fecha");
    clicar(&mut a, &mut st, meio);
    esc(&mut a, false);
    assert_eq!((ferramenta(&a).as_str(), a.painel_faixa), ("mover", None), "o Esc fecha o painel, não o comando");
    clicar(&mut a, &mut st, meio);
    clicar(&mut a, &mut st, Point::new(700.0, 500.0));
    assert_eq!(a.painel_faixa, None, "clicar fora fecha");
}

#[test]
fn segurar_ctrl_inverte_o_snap_e_shift_o_orto_ate_soltar() {
    let mut a = app();
    linha(&mut a, "0");
    let d = a.doc_mut().unwrap();
    let e = d.motor.estado().unwrap();
    d.aplicar(e);
    d.ajustar();
    // O snap só age com um comando pedindo ponto.
    digitar(&mut a, "L ");
    let no_snap = |a: &mut App| {
        let d = a.doc_mut().unwrap();
        (0..d.tamanho().width as i32).step_by(9).filter(|x| {
            d.mouse = Some(Point::new(*x as f32, d.tamanho().height / 2.0 + 3.0));
            d.mover_cursor();
            d.cursor.as_ref().is_some_and(|c| c.snap.is_some())
        }).count()
    };
    assert!(no_snap(&mut a) > 0, "ligado de fábrica");
    let _ = a.update(Msg::Mods(Modifiers::CONTROL));
    assert_eq!(no_snap(&mut a), 0, "Ctrl segurado desliga");
    assert!(a.doc().unwrap().estado.osnap, "o interruptor não muda");
    let _ = a.update(Msg::Mods(Modifiers::empty()));
    assert!(no_snap(&mut a) > 0, "soltou, voltou");
    let _ = a.update(Msg::Interruptor("osnap"));
    assert_eq!(no_snap(&mut a), 0);
    let _ = a.update(Msg::Mods(Modifiers::CONTROL));
    assert!(no_snap(&mut a) > 0, "desligado: Ctrl segurado liga");
    let _ = a.update(Msg::Mods(Modifiers::empty()));

    // Orto: segundo ponto torto sai reto com Shift.
    let clicar = |a: &mut App, p: Point| { let _ = a.update(Msg::Area(EventoArea::Apertar(pelicano::MouseButton::Left, p, p, false))); let _ = a.update(Msg::Area(EventoArea::Soltar(pelicano::MouseButton::Left, p))); };
    clicar(&mut a, Point::new(300.0, 200.0));
    let _ = a.update(Msg::Mods(Modifiers::SHIFT));
    clicar(&mut a, Point::new(500.0, 230.0));
    let _ = a.update(Msg::Mods(Modifiers::empty()));
    clicar(&mut a, Point::new(600.0, 300.0));
    let inclinada: Vec<bool> = a.doc_mut().unwrap().motor.ponte.documento_mut().entidades().iter().filter_map(|e| match &e.geometria {
        feathercad_core::documento::Geometria::Linha { a, b } => Some((a.y - b.y).abs() > 1e-9),
        _ => None,
    }).collect();
    assert_eq!(inclinada, [false, false, true], "com Shift reta, sem Shift livre");
}

#[test]
fn pega_por_dois_cliques_ou_arrastando_e_o_objeto_inteiro_ainda_arrasta() {
    use crate::area::EventoArea::{Apertar, Mover, Soltar};
    use pelicano::MouseButton::Left;
    let mut a = app();
    linha(&mut a, "0"); // de 0;0 a 4;0: na tela (1 px por unidade, origem no meio) é curta; aproxima
    let d = a.doc_mut().unwrap();
    d.vista.escala = 50.0;
    d.invalidar();
    let tela = |d: &Doc, x: f64, y: f64| {
        let (x, y) = d.vista.para_tela(feathercad_core::geom::Ponto::novo(x, y));
        Point::new(x as f32, y as f32)
    };
    let botao = |d: &mut Doc, desce: bool, p: Point| {
        d.area(Mover(p));
        d.area(if desce { Apertar(Left, p, p, false) } else { Soltar(Left, p) });
    };
    let clicar = |d: &mut Doc, p: Point| {
        botao(d, true, p);
        botao(d, false, p);
    };
    let pontas = |d: &mut Doc| match &d.motor.ponte.documento_mut().entidades()[0].geometria {
        feathercad_core::documento::Geometria::Linha { a, b } => [a.x, a.y, b.x, b.y].map(|v| (v * 1e3).round() / 1e3),
        g => panic!("{g:?}"),
    };
    let t = |d: &Doc, x, y| tela(d, x, y);
    let p = t(d, 1.0, 0.0);
    clicar(d, p);
    assert_eq!((d.estado.selecionados, d.pegas.len()), (1, 3));
    // Dois cliques.
    let p = t(d, 4.0, 0.0);
    d.area(Mover(p));
    assert!(d.cursor.as_ref().unwrap().pega.is_some());
    clicar(d, p);
    assert!(d.estado.ferramenta == "pega" && d.pegas.iter().filter(|p| p.ativa).count() == 1);
    let p = t(d, 4.0, 2.0);
    d.area(Mover(p));
    assert!(!d.cursor.as_ref().unwrap().previa.is_empty());
    clicar(d, p);
    assert_eq!((pontas(d), d.estado.ferramenta.as_str(), d.estado.selecionados), ([0.0, 0.0, 4.0, 2.0], "nenhuma", 1));
    // Apertar, arrastar e soltar.
    let (de, para) = (t(d, 0.0, 0.0), t(d, 0.0, -1.0));
    botao(d, true, de);
    botao(d, false, para);
    assert_eq!(pontas(d), [0.0, -1.0, 4.0, 2.0]);
    // Longe das pegas, arrastar leva o objeto inteiro.
    let (de, para) = (t(d, 1.0, -0.25), t(d, 2.0, -0.25));
    botao(d, true, de);
    assert!(d.estado.arrastando && d.pegas.is_empty());
    botao(d, false, para);
    assert_eq!(pontas(d), [1.0, -1.0, 5.0, 2.0]);
    // Com a janela de seleção aberta, o clique numa pega fecha a janela.
    let (de, para) = (t(d, 6.0, 3.0), t(d, 1.0, -1.0));
    clicar(d, de);
    assert!(d.estado.janela_pendente);
    d.area(Mover(para));
    assert!(d.cursor.as_ref().unwrap().pega.is_none());
}

#[test]
fn duplo_clique_entra_no_desenho_da_folha_a_roda_aproxima_e_a_janela_configura() {
    use crate::area::EventoArea::{Apertar, Mover, Roda, Soltar};
    use crate::caixas::{Caixa, MsgCaixa};
    use pelicano::MouseButton::{Left, Middle};
    let mut a = app();
    linha(&mut a, "0");
    let _ = a.update(Msg::Espaco("Layout 1".into()));
    let no_papel = |a: &App, x: f64, y: f64| {
        let (x, y) = a.doc().unwrap().vista.para_tela(feathercad_core::geom::Ponto::novo(x, y));
        Point::new(x as f32, y as f32)
    };
    let duplo = |a: &mut App, p: Point| {
        for _ in 0..2 {
            let d = a.doc_mut().unwrap();
            d.area(Mover(p));
            d.area(Apertar(Left, p, p, false));
            d.area(Soltar(Left, p));
        }
    };
    let escala = |a: &App| a.doc().unwrap().estado.layouts[0].viewports[0].escala_modelo;
    let (meio, fora) = (no_papel(&a, 148.0, 160.0), no_papel(&a, 3.0, 3.0));
    let vista = a.doc().unwrap().vista;
    duplo(&mut a, meio);
    let d = a.doc_mut().unwrap();
    assert!(d.estado.viewport_aberta == Some(1) && !d.estado.janela_pendente, "entrou, sem deixar uma janela de seleção aberta");
    d.area(Roda(100.0, meio));
    assert!(d.vista == vista, "a folha fica parada");
    let depois_da_roda = escala(&a);
    assert!(depois_da_roda > 0.0);
    let d = a.doc_mut().unwrap();
    d.area(Apertar(Middle, meio, meio, false));
    d.area(Mover(Point::new(meio.x + 20.0, meio.y)));
    d.area(Soltar(Middle, Point::new(meio.x + 20.0, meio.y)));
    assert!(d.vista == vista && escala(&a) == depois_da_roda);
    duplo(&mut a, fora);
    let d = a.doc_mut().unwrap();
    assert!(d.estado.viewport_aberta.is_none());
    d.area(Roda(100.0, meio));
    assert!(d.vista != vista, "fora do desenho a roda aproxima a folha");
    // A janela: escala da lista e trava; travada, a roda volta a ser da folha.
    let _ = a.update(Msg::ConfigurarLayout);
    let Some(Caixa::Layout { escalas, .. }) = &a.caixa else { panic!() };
    let um_para_50 = escalas.iter().find(|(e, _)| *e == 50.0).unwrap().1.clone();
    for m in [MsgCaixa::Campo("nome", "Planta".into()), MsgCaixa::Papel("A3".into()), MsgCaixa::Escala(um_para_50), MsgCaixa::Cobrir(true), MsgCaixa::Aplicar] {
        let _ = a.update(Msg::Caixa(m));
    }
    let l = &a.doc().unwrap().estado.layouts[0];
    assert_eq!((l.nome.as_str(), l.papel.as_str(), l.viewports[0].escala_modelo, l.viewports[0].bloqueada), ("Planta", "A3", 50.0, true));
    assert!(a.caixa.is_none() && a.doc().unwrap().estado.aba.as_deref() == Some("Planta"));
    let _ = a.update(Msg::Viewport);
    let d = a.doc_mut().unwrap();
    assert_eq!(d.estado.viewport_aberta, Some(1));
    d.area(Roda(100.0, meio));
    assert_eq!(escala(&a), 50.0);
    let _ = a.update(Msg::ConfigurarLayout);
    let _ = a.update(Msg::Caixa(MsgCaixa::Descartar));
    let e = &a.doc().unwrap().estado;
    assert!(e.aba.is_none() && e.layouts.len() == 1);
}

#[test]
fn a_moldura_se_escolhe_pela_borda_move_estica_e_apaga() {
    use crate::area::EventoArea::{Apertar, Mover, Soltar};
    use pelicano::{Key, Modifiers, MouseButton::Left, NamedKey};
    let mut a = app();
    linha(&mut a, "0");
    let _ = a.update(Msg::Espaco("Layout 1".into()));
    let puxar = |a: &mut App, de: (f64, f64), dx: f64, dy: f64| {
        let d = a.doc_mut().unwrap();
        let px = |x: f64, y: f64| {
            let (x, y) = d.vista.para_tela(feathercad_core::geom::Ponto::novo(x, y));
            Point::new(x as f32, y as f32)
        };
        let (p, q) = (px(de.0, de.1), px(de.0 + dx, de.1 + dy));
        d.area(Mover(p));
        d.area(Apertar(Left, p, p, false));
        d.area(Mover(q));
        d.area(Soltar(Left, q));
        assert!(d.erro.is_none(), "{:?}", d.erro);
    };
    let caixas = |a: &mut App| {
        let d = a.doc_mut().unwrap();
        d.motor.ponte.documento_mut().layouts()[0].viewports.iter().map(|v| v.caixa()).map(|(a, b)| [a.x, a.y, b.x, b.y]).collect::<Vec<_>>()
    };
    let inicio = caixas(&mut a);
    let [x0, y0, x1, y1] = inicio[0];
    let borda = (a.doc_mut().unwrap().motor.ponte.documento_mut().layouts()[0].viewports[0].caixa().0.x, 60.0);
    puxar(&mut a, borda, 0.0, 0.0);
    assert!(a.doc().unwrap().moldura_escolhida() == Some(1) && caixas(&mut a) == inicio, "um clique só escolhe");
    puxar(&mut a, borda, 10.0, 5.0);
    let perto = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1);
    let q = caixas(&mut a)[0];
    assert!(perto(q, [x0 + 10.0, y0 + 5.0, x1 + 10.0, y1 + 5.0]), "{q:?}");
    let c = a.doc_mut().unwrap().motor.ponte.documento_mut().layouts()[0].viewports[0].caixa().1;
    puxar(&mut a, (c.x, c.y), -60.0, -40.0);
    let q = caixas(&mut a)[0];
    assert!(perto(q, [x0 + 10.0, y0 + 5.0, x1 - 50.0, y1 - 35.0]), "{q:?}");
    let _ = a.update(Msg::MolduraNova);
    assert!(caixas(&mut a).len() == 2 && a.doc().unwrap().moldura_escolhida() == Some(2));
    let _ = a.tecla(Key::Named(NamedKey::Escape), Modifiers::empty());
    let _ = a.tecla(Key::Named(NamedKey::Delete), Modifiers::empty());
    assert_eq!(caixas(&mut a).len(), 2, "sem escolhida o Delete não apaga moldura");
    let _ = a.update(Msg::MolduraNova);
    let _ = a.tecla(Key::Named(NamedKey::Delete), Modifiers::empty());
    assert_eq!(caixas(&mut a).len(), 2);
    for _ in 0..5 {
        a.doc_mut().unwrap().pedir("desfazer", serde_json::Value::Null);
    }
    assert_eq!(caixas(&mut a), inicio);
}

#[test]
fn muitos_layouts_nao_empurram_os_interruptores_para_fora_da_janela() {
    let mut a = app();
    for _ in 0..12 {
        let _ = a.update(Msg::NovoLayout);
    }
    assert!(a.doc().unwrap().estado.layouts.len() >= 12);
    let (tema, st) = (a.theme(), pelicano::States::default());
    for largura in [900.0, 1100.0, 1360.0, 1920.0] {
        let _ = a.update(Msg::Tamanho(Size::new(largura, 560.0)));
        let mut r = pelicano::Renderer::new();
        r.begin(a.tamanho_janela, 1.0, tema.background);
        let el = a.view_window(WindowId::MAIN);
        let no = pelicano::layout(&el, a.tamanho_janela, &mut r, &st, &tema);
        let arvore = pelicano::access_tree(&el, &no, &mut r, &st, &tema, "");
        for chave in ["rodape.snap", "rodape.orto", "rodape.osnap"] {
            let rotulo = t(chave);
            let b = arvore.nodes.iter().rev().find(|(_, n)| n.label() == Some(rotulo.as_str())).and_then(|(_, n)| n.bounds()).unwrap_or_else(|| panic!("sem {rotulo}"));
            assert!(b.x1 <= f64::from(largura) - 10.0 && b.x1 - b.x0 > 20.0, "{rotulo} em {largura}: {b:?}");
        }
    }
}
