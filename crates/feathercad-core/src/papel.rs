//! O espaço do papel: os layouts (uma folha em milímetros) e as viewports por onde o Modelo aparece nela.
//!
//! O papel tem as próprias entidades (`Espaco::Layout`), em milímetros, com a origem no canto de baixo à esquerda da
//! folha. A viewport não copia nada: é uma [`Vista`] do Modelo encaixada na moldura ([`Documento::vista_da_viewport`]), e
//! por isso tudo o que o mouse faz no Modelo vale por dentro dela sem conta nova.

use crate::documento::{Documento, Espaco, Id, InfoLayout, Passo, Viewport};
use crate::folha::{papel_mm, ESCALAS};
use crate::geom::Ponto;
use crate::vista::Vista;

/// Margem, em mm, entre a folha e a viewport de um layout novo (as dos layouts que os arquivos já gravados trazem).
const MARGENS: (f64, f64) = (23.5, 20.0);

/// A menor viewport e a maior medida de papel aceitas, em mm.
const MENOR_MOLDURA: f64 = 5.0;
const MAIOR_MEDIDA: f64 = 20_000.0;

/// Um retângulo: canto de baixo à esquerda e canto de cima à direita.
pub type Caixa = (Ponto, Ponto);

impl Viewport {
    /// Uma viewport que mostra o desenho todo, na moldura `caixa` (mm de papel).
    pub fn nova(id: Id, (min, max): Caixa) -> Self {
        Self {
            id,
            centro_papel: Ponto::novo((min.x + max.x) / 2.0, (min.y + max.y) / 2.0),
            largura_papel: max.x - min.x,
            altura_papel: max.y - min.y,
            centro_modelo: Ponto::novo(0.0, 0.0),
            escala_modelo: 0.0,
            ativa: true,
            bloqueada: false,
        }
    }

    /// A moldura, em mm de papel.
    pub fn caixa(&self) -> Caixa {
        let (c, w, h) = (self.centro_papel, self.largura_papel / 2.0, self.altura_papel / 2.0);
        (Ponto::novo(c.x - w, c.y - h), Ponto::novo(c.x + w, c.y + h))
    }

    /// A escala segue o desenho (ninguém escolheu uma nem deu zoom)?
    pub fn automatica(&self) -> bool {
        self.escala_modelo <= 0.0
    }
}

impl InfoLayout {
    /// Um layout com uma viewport que toma a folha, menos as margens.
    pub fn novo(nome: impl Into<String>, papel: impl Into<String>, largura_mm: f64, altura_mm: f64) -> Self {
        let caixa = (Ponto::novo(MARGENS.0, MARGENS.1), Ponto::novo(largura_mm - MARGENS.0, altura_mm - MARGENS.1));
        Self { nome: nome.into(), papel: papel.into(), largura_mm, altura_mm, viewports: vec![Viewport::nova(1, caixa)], viewport_ativa: Some(1) }
    }

    /// A folha toda, em mm.
    pub fn caixa(&self) -> Caixa {
        (Ponto::novo(0.0, 0.0), Ponto::novo(self.largura_mm, self.altura_mm))
    }
}

/// Os layouts com que todo desenho nasce.
pub fn layouts_de_fabrica() -> Vec<InfoLayout> {
    ["Layout 1", "Layout 2"].map(|n| InfoLayout::novo(n, "A4", 297.0, 210.0)).to_vec()
}

impl Documento {
    /// O nome do layout na tela; `None` = a aba Modelo.
    pub fn aba(&self) -> Option<&str> {
        self.aba.as_deref()
    }

    /// Onde se desenha e se escolhe agora: o Modelo (na aba dele ou dentro de uma viewport) ou o papel do layout.
    pub fn espaco_ativo(&self) -> &Espaco {
        &self.espaco_ativo
    }

    pub fn layout(&self, nome: &str) -> Option<&InfoLayout> {
        self.layouts.iter().find(|l| l.nome == nome)
    }

    pub fn layout_da_aba(&self) -> Option<&InfoLayout> {
        self.layout(self.aba.as_deref()?)
    }

    pub fn viewport_aberta(&self) -> Option<&Viewport> {
        let id = self.viewport_aberta?;
        self.layout_da_aba()?.viewports.iter().find(|v| v.id == id)
    }

    /// Mostra um layout, ou o Modelo (`None`). `false` se ele não existe (e nada muda).
    pub fn abrir_aba(&mut self, nome: Option<&str>) -> bool {
        if nome.is_some_and(|n| self.layout(n).is_none()) {
            return false;
        }
        if self.aba.as_deref() != nome || self.viewport_aberta.is_some() {
            self.aba = nome.map(str::to_string);
            self.viewport_aberta = None;
            self.mudou_so_a_aba();
        }
        true
    }

    /// Entra numa viewport do layout na tela (o mouse passa a agir no Modelo por ela), ou sai (`None`).
    pub fn viewport_entrar(&mut self, id: Option<Id>) {
        let id = id.filter(|id| self.layout_da_aba().is_some_and(|l| l.viewports.iter().any(|v| v.id == *id)));
        if self.viewport_aberta != id {
            self.viewport_aberta = id;
            self.mudou_so_a_aba();
        }
    }

    /// A versão sobe (o quadro precisa refazer), mas olhar outro layout não é alteração a salvar.
    fn mudou_so_a_aba(&mut self) {
        let limpo = !self.sujo();
        self.acertar_espaco();
        self.mudou_so_o_papel();
        if limpo {
            self.marcar_salvo();
        }
    }

    pub(crate) fn acertar_espaco(&mut self) {
        self.espaco_ativo = match (&self.aba, self.viewport_aberta) {
            (Some(nome), None) => Espaco::Layout(nome.clone()),
            _ => Espaco::Modelo,
        };
    }

    /// Quem desenha por fora da tela (o MCP) trabalha no Modelo, qualquer que seja a aba, até [`Documento::retomar_aba`].
    pub fn trabalhar_no_modelo(&mut self) {
        self.espaco_ativo = Espaco::Modelo;
    }

    pub fn retomar_aba(&mut self) {
        self.acertar_espaco();
    }

    pub(crate) fn mudou_so_o_papel(&mut self) {
        self.mudou();
        self.mudancas_do_papel += 1;
    }

    /// Sobe quando as entidades, camadas ou blocos mudam, e não quando só um layout ou viewport muda: enquanto for a
    /// mesma, o Modelo já pintado numa viewport continua valendo.
    pub fn versao_do_modelo(&self) -> u64 {
        self.versao() - self.mudancas_do_papel
    }

    fn caixa_do_modelo_guardada(&self) -> Option<Caixa> {
        let versao = self.versao_do_modelo();
        if let Some((v, caixa)) = *self.caixa_do_modelo.read().unwrap_or_else(|e| e.into_inner()) {
            if v == versao {
                return caixa;
            }
        }
        let caixa = self.caixa_em(&Espaco::Modelo);
        *self.caixa_do_modelo.write().unwrap_or_else(|e| e.into_inner()) = Some((versao, caixa));
        caixa
    }

    /// O ponto do Modelo no meio da viewport e o denominador da escala, com a automática já resolvida.
    pub fn enquadramento(&self, v: &Viewport) -> (Ponto, f64) {
        if !v.automatica() {
            return (v.centro_modelo, v.escala_modelo);
        }
        let Some((min, max)) = self.caixa_do_modelo_guardada() else { return (Ponto::novo(0.0, 0.0), 1.0) };
        let mm = self.milimetros_da_unidade();
        let precisa = ((max.x - min.x) * mm / v.largura_papel).max((max.y - min.y) * mm / v.altura_papel);
        let escala = ESCALAS.iter().copied().find(|e| *e >= precisa).unwrap_or_else(|| precisa.ceil());
        (Ponto::novo((min.x + max.x) / 2.0, (min.y + max.y) / 2.0), escala)
    }

    /// A vista do Modelo por uma viewport, com `papel` a vista da folha (pixels por mm): o mesmo ponto do Modelo cai no
    /// mesmo pixel em que a viewport o mostra. Vale para a tela toda; quem recorta é a moldura.
    pub fn vista_da_viewport(&self, v: &Viewport, papel: &Vista) -> Vista {
        let (centro, denominador) = self.enquadramento(v);
        let mm_por_unidade = self.milimetros_da_unidade() / denominador;
        Vista {
            centro: Ponto::novo(centro.x + (papel.centro.x - v.centro_papel.x) / mm_por_unidade, centro.y + (papel.centro.y - v.centro_papel.y) / mm_por_unidade),
            escala: papel.escala * mm_por_unidade,
            rotacao_x: 0.0,
            rotacao_z: 0.0,
            ..*papel
        }
    }

    // ---------------------------------------------------------------- arquivo

    /// Nada foi feito no papel: os layouts são os de fábrica, sem nada desenhado.
    pub fn papel_de_fabrica(&self) -> bool {
        self.layouts == layouts_de_fabrica() && self.entidades().iter().all(|e| e.espaco == Espaco::Modelo)
    }

    /// Os layouts de um arquivo, com o que não presta consertado (medida impossível, nome repetido). `de_antes`: de uma
    /// versão em que a aba era só aparência; lá o que se desenhou com um layout na tela aparecia junto do Modelo, em
    /// coordenadas dele, e vem para o Modelo. Devolve quantos objetos vieram.
    pub fn receber_layouts(&mut self, lidos: Vec<InfoLayout>, de_antes: bool) -> usize {
        let medida = |v: f64, menor: f64| v.is_finite() && (menor..=MAIOR_MEDIDA).contains(&v);
        self.layouts.clear();
        for mut l in lidos {
            let nome = if l.nome.trim().is_empty() { "Layout".to_string() } else { l.nome.trim().to_string() };
            let mut n = 1;
            l.nome = nome.clone();
            while self.nome_de_layout(&l.nome, None).is_err() {
                n += 1;
                l.nome = format!("{nome} ({n})");
            }
            if !(medida(l.largura_mm, MENOR_MOLDURA) && medida(l.altura_mm, MENOR_MOLDURA)) {
                (l.papel, l.largura_mm, l.altura_mm) = ("A4".into(), 297.0, 210.0);
            }
            l.viewports.retain(|v| medida(v.largura_papel, MENOR_MOLDURA) && medida(v.altura_papel, MENOR_MOLDURA) && medida(v.centro_papel.x.abs(), 0.0) && medida(v.centro_papel.y.abs(), 0.0));
            for (i, v) in l.viewports.iter_mut().enumerate() {
                v.id = i as Id + 1;
                let intocada = de_antes && v.escala_modelo == 1.0 && v.centro_modelo == Ponto::novo(0.0, 0.0);
                if intocada || !(v.escala_modelo.is_finite() && v.escala_modelo > 0.0) {
                    v.escala_modelo = 0.0;
                }
            }
            self.layouts.push(l);
        }
        let mut vieram = 0;
        for i in 0..self.entidades.len() {
            let Espaco::Layout(nome) = &self.entidades[i].espaco else { continue };
            if de_antes {
                self.entidades[i].espaco = Espaco::Modelo;
                vieram += 1;
            } else if self.layout(nome).is_none() {
                let novo = InfoLayout::novo(nome.clone(), "A4", 297.0, 210.0);
                self.layouts.push(novo); // sem o layout dele, o objeto nunca mais apareceria
            }
        }
        vieram
    }

    // ---------------------------------------------------------------- mudar

    /// Troca os layouts num passo de desfazer; `passos` = o que desfaz o que a mesma edição já mexeu nas entidades.
    fn trocar_layouts(&mut self, novos: Vec<InfoLayout>, mut passos: Vec<Passo>) {
        if novos == self.layouts {
            return;
        }
        let so_o_papel = passos.is_empty();
        passos.push(Passo::Layouts(std::mem::replace(&mut self.layouts, novos)));
        self.desfazer.push(if so_o_papel { passos.remove(0) } else { Passo::Lote(passos) });
        self.refazer.clear();
        if so_o_papel {
            self.mudou_so_o_papel();
        } else {
            self.mudou();
        }
    }

    /// Devolve os layouts de um passo do histórico e acerta a tela, que pode estar num que mudou de nome ou sumiu.
    pub(crate) fn repor_layouts(&mut self, antes: Vec<InfoLayout>) -> Vec<InfoLayout> {
        self.mudancas_do_papel += 1; // o `aplicar` já subiu a versão
        let agora = std::mem::replace(&mut self.layouts, antes);
        if let Some(nome) = self.aba.take() {
            let mesmo_lugar = || agora.iter().position(|l| l.nome == nome).filter(|_| agora.len() == self.layouts.len()).map(|i| self.layouts[i].nome.clone());
            self.aba = if self.layout(&nome).is_some() { Some(nome) } else { mesmo_lugar() };
            self.viewport_aberta = self.viewport_aberta().map(|v| v.id);
        }
        self.acertar_espaco();
        agora
    }

    /// Cria um layout com uma viewport que mostra o desenho todo. O erro é a chave da mensagem.
    pub fn layout_novo(&mut self, nome: &str, papel: &str, em_pe: bool) -> Result<(), &'static str> {
        let nome = self.nome_de_layout(nome, None)?;
        let (w, h) = papel_mm(papel).ok_or("papel.semPapel")?;
        let mut novos = self.layouts.clone();
        novos.push(if em_pe { InfoLayout::novo(nome, papel, h, w) } else { InfoLayout::novo(nome, papel, w, h) });
        self.trocar_layouts(novos, Vec::new());
        Ok(())
    }

    /// O nome aparado, se serve para o layout `de` (`None` = um novo): nem vazio, nem repetido, nem o da aba Modelo.
    fn nome_de_layout(&self, nome: &str, de: Option<&str>) -> Result<String, &'static str> {
        let nome = nome.trim();
        let igual = |a: &str| a.to_lowercase() == nome.to_lowercase();
        if nome.is_empty() {
            return Err("papel.semNome");
        }
        if ["Modelo", "Model"].into_iter().any(igual) || self.layouts.iter().any(|l| Some(l.nome.as_str()) != de && igual(&l.nome)) {
            return Err("papel.nomeRepetido");
        }
        Ok(nome.to_string())
    }

    /// A vista em que o mouse age: a da tela, ou a do Modelo pela viewport em que se entrou.
    pub fn vista_de_trabalho(&self, tela: &Vista) -> Vista {
        self.viewport_aberta().map_or(*tela, |v| self.vista_da_viewport(v, tela))
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documento::Unidade;

    fn papel() -> Vista {
        Vista { centro: Ponto::novo(148.5, 105.0), escala: 2.0, largura: 800.0, altura: 600.0, rotacao_x: 0.0, rotacao_z: 0.0 }
    }

    #[test]
    fn dez_metros_a_um_para_cinquenta_medem_duzentos_milimetros_no_papel() {
        let mut d = Documento::default().com_unidade(Some(Unidade::Metro));
        d.adicionar_linha(Ponto::novo(1000.0, 5.0), Ponto::novo(1010.0, 5.0));
        let v = d.layouts()[0].viewports[0].clone();
        assert_eq!(d.enquadramento(&v), (Ponto::novo(1005.0, 5.0), 50.0), "a automática é a menor escala padrão que mostra tudo");
        let vista = d.vista_da_viewport(&v, &papel());
        let (a, b) = (vista.para_tela(Ponto::novo(1000.0, 5.0)), vista.para_tela(Ponto::novo(1010.0, 5.0)));
        assert!((b.0 - a.0 - 400.0).abs() < 1e-6, "200 mm a 2 px por mm: {a:?} {b:?}");
        assert!(((a.0 + b.0) / 2.0 - 400.0).abs() < 1e-6 && (a.1 - 300.0).abs() < 1e-6, "no meio da folha, que está no meio da tela");
    }

    #[test]
    fn cada_aba_mostra_e_desenha_no_proprio_espaco_e_olhar_nao_suja() {
        let mut d = Documento::default();
        let no_modelo = d.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(9.0, 0.0));
        d.marcar_salvo();
        let modelo = d.versao_do_modelo();
        assert!(!d.abrir_aba(Some("não existe")));
        assert!(d.abrir_aba(Some("Layout 1")));
        assert!(!d.sujo() && d.caixa().is_none() && d.versao_do_modelo() == modelo);
        let no_papel = d.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(50.0, 0.0));
        let ve = |d: &Documento, id| d.visivel(d.entidade(id).unwrap());
        assert!(ve(&d, no_papel) && !ve(&d, no_modelo));
        d.viewport_entrar(Some(1));
        assert!(ve(&d, no_modelo) && !ve(&d, no_papel), "dentro da viewport o que vale é o Modelo");
        d.viewport_entrar(None);
        d.trabalhar_no_modelo();
        assert!(ve(&d, no_modelo), "o MCP desenha no Modelo com um layout na tela");
        d.retomar_aba();
        assert!(ve(&d, no_papel));
        d.abrir_aba(None);
        assert_eq!(d.caixa().unwrap().1.x, 9.0);
    }
}
