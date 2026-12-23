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

/// O que a janela de configurar um layout muda, tudo num passo de desfazer.
#[derive(Clone, Debug)]
pub struct AjusteDeLayout {
    pub nome: String,
    pub papel: String,
    pub em_pe: bool,
    pub viewport: Option<AjusteDeViewport>,
}

#[derive(Clone, Copy, Debug)]
pub struct AjusteDeViewport {
    pub id: Id,
    /// O denominador; `None` = automática.
    pub escala: Option<f64>,
    pub bloqueada: bool,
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

    /// Muda nome, papel e orientação de um layout, e a escala e a trava de uma viewport dele. As molduras acompanham o
    /// tamanho da folha. O erro é a chave da mensagem.
    pub fn layout_configurar(&mut self, de: &str, a: &AjusteDeLayout) -> Result<(), &'static str> {
        let nome = self.nome_de_layout(&a.nome, Some(de))?;
        let mut novos = self.layouts.clone();
        let l = novos.iter_mut().find(|l| l.nome == de).ok_or("papel.naoExiste")?;
        // O mesmo papel fica com a medida que tem: pode ser um que não está na lista.
        let (w, h) = if a.papel == l.papel { (l.largura_mm.max(l.altura_mm), l.largura_mm.min(l.altura_mm)) } else { papel_mm(&a.papel).ok_or("papel.semPapel")? };
        let (w, h) = if a.em_pe { (h, w) } else { (w, h) };
        let (kx, ky) = (w / l.largura_mm, h / l.altura_mm);
        if let Some(p) = &a.viewport {
            let escala = match p.escala {
                Some(e) if !(e.is_finite() && e > 0.0) => return Err("papel.semEscala"),
                e => e,
            };
            let v = l.viewports.iter_mut().find(|v| v.id == p.id).ok_or("papel.naoExiste")?;
            v.centro_modelo = self.enquadramento(v).0; // a automática passa a fixa sem sair do lugar
            v.escala_modelo = escala.unwrap_or(0.0);
            v.bloqueada = p.bloqueada;
            if escala.is_none() {
                v.centro_modelo = Ponto::novo(0.0, 0.0);
            }
        }
        for v in &mut l.viewports {
            v.centro_papel = Ponto::novo(v.centro_papel.x * kx, v.centro_papel.y * ky);
            v.largura_papel *= kx;
            v.altura_papel *= ky;
        }
        (l.nome, l.papel, l.largura_mm, l.altura_mm) = (nome.clone(), a.papel.clone(), w, h);
        let mut passos = Vec::new();
        if nome != de {
            for e in self.entidades.iter_mut().filter(|e| matches!(&e.espaco, Espaco::Layout(n) if n == de)) {
                passos.push(Passo::Trocou(e.clone()));
                e.espaco = Espaco::Layout(nome.clone());
            }
        }
        self.trocar_layouts(novos, passos);
        if self.aba.as_deref() == Some(de) {
            self.aba = Some(nome);
            self.acertar_espaco();
        }
        Ok(())
    }

    /// Apaga um layout e o que foi desenhado nele. O último fica: um desenho sempre tem uma folha.
    pub fn layout_apagar(&mut self, nome: &str) -> Result<(), &'static str> {
        if self.layout(nome).is_none() {
            return Err("papel.naoExiste");
        }
        if self.layouts.len() == 1 {
            return Err("papel.ultimo");
        }
        let novos = self.layouts.iter().filter(|l| l.nome != nome).cloned().collect();
        let (saem, ficam) = std::mem::take(&mut self.entidades).into_iter().partition(|e| matches!(&e.espaco, Espaco::Layout(n) if n == nome));
        self.entidades = ficam;
        let saem: Vec<_> = saem;
        self.trocar_layouts(novos, saem.into_iter().map(Passo::Removeu).collect());
        if self.aba.as_deref() == Some(nome) {
            (self.aba, self.viewport_aberta) = (None, None);
            self.acertar_espaco();
        }
        Ok(())
    }

    /// Mexe nas viewports do layout na tela, num passo de desfazer.
    fn mudar_viewports(&mut self, f: impl FnOnce(&mut Vec<Viewport>) -> Result<(), &'static str>) -> Result<(), &'static str> {
        let mut novos = self.layouts.clone();
        let aba = self.aba.as_deref();
        f(&mut novos.iter_mut().find(|l| Some(l.nome.as_str()) == aba).ok_or("papel.naoExiste")?.viewports)?;
        self.trocar_layouts(novos, Vec::new());
        Ok(())
    }

    /// Mais uma viewport, no meio da folha e com metade do tamanho dela, mostrando o desenho todo.
    pub fn viewport_nova(&mut self) -> Result<(), &'static str> {
        let (_, max) = self.layout_da_aba().ok_or("papel.naoExiste")?.caixa();
        let caixa = (Ponto::novo(max.x / 4.0, max.y / 4.0), Ponto::novo(max.x * 0.75, max.y * 0.75));
        self.mudar_viewports(|vs| {
            let id = vs.iter().map(|v| v.id).max().unwrap_or(0) + 1;
            vs.push(Viewport::nova(id, caixa));
            Ok(())
        })
    }

    /// Muda a moldura de lugar ou de tamanho. Movida, o desenho vai junto; com outro tamanho e escala fixa, ele fica onde
    /// está na folha e a moldura mostra mais ou menos dele.
    pub fn viewport_moldura(&mut self, id: Id, (min, max): Caixa) -> Result<(), &'static str> {
        let (w, h) = (max.x - min.x, max.y - min.y);
        let cabe = |v: f64| (MENOR_MOLDURA..=MAIOR_MEDIDA).contains(&v);
        if !(cabe(w) && cabe(h) && [min.x, min.y].iter().all(|v| v.abs() <= MAIOR_MEDIDA)) {
            return Err("papel.molduraPequena");
        }
        let mm = self.milimetros_da_unidade();
        self.mudar_viewports(|vs| {
            let v = vs.iter_mut().find(|v| v.id == id).ok_or("papel.naoExiste")?;
            let centro = Ponto::novo((min.x + max.x) / 2.0, (min.y + max.y) / 2.0);
            let outro_tamanho = (w - v.largura_papel).abs() > 1e-6 || (h - v.altura_papel).abs() > 1e-6;
            if outro_tamanho && !v.automatica() {
                let k = v.escala_modelo / mm;
                v.centro_modelo = Ponto::novo(v.centro_modelo.x + (centro.x - v.centro_papel.x) * k, v.centro_modelo.y + (centro.y - v.centro_papel.y) * k);
            }
            (v.centro_papel, v.largura_papel, v.altura_papel) = (centro, w, h);
            Ok(())
        })
    }

    /// Tira a moldura da folha; o desenho não muda.
    pub fn viewport_apagar(&mut self, id: Id) -> Result<(), &'static str> {
        self.mudar_viewports(|vs| {
            let i = vs.iter().position(|v| v.id == id).ok_or("papel.naoExiste")?;
            vs.remove(i);
            Ok(())
        })?;
        if self.viewport_aberta == Some(id) {
            self.viewport_entrar(None);
        }
        Ok(())
    }

    /// A viewport do layout na tela que contém o ponto da folha (a de cima, se há mais de uma).
    pub fn viewport_em(&self, p: Ponto) -> Option<Id> {
        let dentro = |v: &&Viewport| {
            let (min, max) = v.caixa();
            p.x >= min.x && p.x <= max.x && p.y >= min.y && p.y <= max.y
        };
        self.layout_da_aba()?.viewports.iter().rev().find(dentro).map(|v| v.id)
    }

    /// Anda com o Modelo (`dx`, `dy` em pixels) e aproxima por `fator` em volta do pixel (`x`, `y`), na viewport em que se
    /// entrou. `false` = não há uma, ou a escala dela está travada. Andar e aproximar em seguida é um passo de desfazer só.
    pub fn viewport_navegar(&mut self, tela: &Vista, (x, y): (f64, f64), (dx, dy): (f64, f64), fator: f64) -> bool {
        let Some(v) = self.viewport_aberta().filter(|v| !v.bloqueada && fator.is_finite() && fator > 0.0) else { return false };
        let (id, (centro, escala)) = (v.id, self.enquadramento(v));
        let vista = self.vista_da_viewport(v, tela);
        let p = vista.para_mundo(x, y);
        let nova = escala / fator;
        if !(1e-6..=1e9).contains(&nova) {
            return false;
        }
        let centro = Ponto::novo(p.x + (centro.x - p.x) / fator - dx / (vista.escala * fator), p.y + (centro.y - p.y) / fator + dy / (vista.escala * fator));
        let mut novos = self.layouts.clone();
        let mexer = |ls: &mut [InfoLayout], aba: Option<&str>| {
            if let Some(v) = ls.iter_mut().find(|l| Some(l.nome.as_str()) == aba).and_then(|l| l.viewports.iter_mut().find(|v| v.id == id)) {
                (v.centro_modelo, v.escala_modelo) = (centro, nova);
            }
        };
        mexer(&mut novos, self.aba.as_deref());
        // O passo de antes só difere nesta mesma navegação: ele já desfaz as duas.
        let continua = match self.desfazer.last() {
            Some(Passo::Layouts(antes)) => {
                let mut antes = antes.clone();
                mexer(&mut antes, self.aba.as_deref());
                antes == novos
            }
            _ => false,
        };
        if continua && self.sujo() {
            self.layouts = novos;
            self.refazer.clear();
            self.mudou_so_o_papel();
        } else {
            self.trocar_layouts(novos, Vec::new());
        }
        true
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
    fn trocar_a_unidade_nao_muda_o_que_a_janela_mostra() {
        let mut d = Documento::default().com_unidade(Some(Unidade::Pe));
        d.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(800.0, 0.0));
        d.layouts[0].viewports[0].escala_modelo = 304.8;
        let ver = |d: &Documento| d.vista_da_viewport(&d.layouts()[0].viewports[0], &papel()).para_tela(Ponto::novo(100.0, 50.0));
        let antes = ver(&d);
        d.definir_unidade(Some(Unidade::Milimetro));
        let depois = ver(&d);
        assert!((antes.0 - depois.0).abs() < 1e-6 && (antes.1 - depois.1).abs() < 1e-6, "{antes:?} {depois:?}");
        assert!((d.layouts()[0].viewports[0].escala_modelo - 1.0).abs() < 1e-9, "a folha marcada em pés e desenhada em mm está em 1:1");
    }

    #[test]
    fn navegar_na_viewport_segura_o_ponto_sob_o_mouse_desfaz_de_uma_vez_e_a_trava_impede() {
        let mut d = Documento::default().com_unidade(Some(Unidade::Metro));
        d.adicionar_linha(Ponto::novo(1000.0, 5.0), Ponto::novo(1010.0, 5.0));
        d.abrir_aba(Some("Layout 1"));
        let tela = papel();
        assert!(!d.viewport_navegar(&tela, (0.0, 0.0), (1.0, 1.0), 1.0), "fora da viewport quem anda é a folha");
        assert_eq!((d.viewport_em(Ponto::novo(148.0, 100.0)), d.viewport_em(Ponto::novo(2.0, 2.0))), (Some(1), None));
        d.viewport_entrar(Some(1));
        let (antes, marca) = (d.vista_de_trabalho(&tela), d.marca_do_historico());
        let p = antes.para_mundo(300.0, 200.0);
        for _ in 0..3 {
            assert!(d.viewport_navegar(&tela, (300.0, 200.0), (0.0, 0.0), 1.25));
        }
        let v = d.vista_de_trabalho(&tela);
        assert!(v.para_mundo(300.0, 200.0).distancia(p) < 1e-9 && (v.escala / antes.escala - 1.953125).abs() < 1e-9);
        assert!(d.viewport_navegar(&tela, (0.0, 0.0), (30.0, -10.0), 1.0));
        let (x, y) = d.vista_de_trabalho(&tela).para_tela(p);
        assert!((x - 330.0).abs() < 1e-6 && (y - 190.0).abs() < 1e-6, "{x} {y}");
        assert!(d.desfazer() && d.marca_do_historico() == marca && d.vista_de_trabalho(&tela) == antes, "um Ctrl+Z só");
        // Escolher a escala não tira o desenho do lugar, e travada não anda.
        let a = AjusteDeLayout { nome: "Layout 1".into(), papel: "A4".into(), em_pe: false, viewport: Some(AjusteDeViewport { id: 1, escala: Some(100.0), bloqueada: true }) };
        d.layout_configurar("Layout 1", &a).unwrap();
        let v = d.viewport_aberta().unwrap().clone();
        assert_eq!(d.enquadramento(&v), (Ponto::novo(1005.0, 5.0), 100.0));
        assert!(!d.viewport_navegar(&tela, (0.0, 0.0), (5.0, 0.0), 1.0));
    }

    #[test]
    fn moldura_nova_movida_esticada_e_apagada_desfaz_e_o_desenho_fica_onde_estava() {
        let mut d = Documento::default().com_unidade(Some(Unidade::Metro));
        d.adicionar_linha(Ponto::novo(1000.0, 5.0), Ponto::novo(1010.0, 5.0));
        assert_eq!(d.viewport_nova(), Err("papel.naoExiste"), "no Modelo não há onde pôr");
        d.abrir_aba(Some("Layout 1"));
        let marca = d.marca_do_historico();
        d.viewport_nova().unwrap();
        assert_eq!(d.viewport_em(Ponto::novo(148.0, 100.0)), Some(2), "a nova fica por cima");
        let caixa = |a: f64, b: f64, c: f64, e: f64| (Ponto::novo(a, b), Ponto::novo(c, e));
        assert_eq!(d.viewport_moldura(2, caixa(10.0, 10.0, 12.0, 50.0)), Err("papel.molduraPequena"));
        let fixa = AjusteDeLayout { nome: "Layout 1".into(), papel: "A4".into(), em_pe: false, viewport: Some(AjusteDeViewport { id: 2, escala: Some(100.0), bloqueada: false }) };
        d.layout_configurar("Layout 1", &fixa).unwrap();
        let na_tela = |d: &Documento| {
            let v = d.layout_da_aba().unwrap().viewports.iter().find(|v| v.id == 2).unwrap();
            d.vista_da_viewport(v, &papel()).para_tela(Ponto::novo(1005.0, 5.0))
        };
        let (min, max) = d.layout_da_aba().unwrap().viewports[1].caixa();
        let antes = na_tela(&d);
        d.viewport_moldura(2, (min, Ponto::novo(max.x + 40.0, max.y + 20.0))).unwrap();
        let depois = na_tela(&d);
        assert!((antes.0 - depois.0).abs() < 1e-6 && (antes.1 - depois.1).abs() < 1e-6, "esticar só mostra mais: {antes:?} {depois:?}");
        d.viewport_moldura(2, (Ponto::novo(min.x + 10.0, min.y), Ponto::novo(max.x + 50.0, max.y + 20.0))).unwrap();
        assert!((na_tela(&d).0 - antes.0 - 20.0).abs() < 1e-6, "mover leva o desenho: 10 mm a 2 px por mm");
        d.viewport_entrar(Some(2));
        d.viewport_apagar(2).unwrap();
        assert!(d.viewport_aberta().is_none() && d.layouts()[0].viewports.len() == 1);
        while d.marca_do_historico() != marca {
            assert!(d.desfazer());
        }
        assert_eq!(d.layouts(), layouts_de_fabrica());
    }

    #[test]
    fn configurar_e_apagar_layout_levam_o_que_foi_desenhado_nele_e_desfazem() {
        let mut d = Documento::default();
        d.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(9.0, 0.0));
        d.abrir_aba(Some("Layout 1"));
        let id = d.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(50.0, 0.0));
        let inicio = d.layouts().to_vec();
        let ajuste = |nome: &str, papel: &str| AjusteDeLayout { nome: nome.into(), papel: papel.into(), em_pe: true, viewport: None };
        assert_eq!(d.layout_configurar("Layout 1", &ajuste("layout 2", "A3")), Err("papel.nomeRepetido"));
        assert_eq!(d.layout_configurar("Layout 1", &ajuste("Planta", "Z9")), Err("papel.semPapel"));
        d.layout_configurar("Layout 1", &ajuste("Planta", "A3")).unwrap();
        let l = d.layout_da_aba().unwrap();
        assert_eq!((l.nome.as_str(), l.largura_mm, l.altura_mm), ("Planta", 297.0, 420.0));
        let (min, max) = l.viewports[0].caixa();
        assert!(min.x > 0.0 && min.y > 0.0 && max.x < 297.0 && max.y < 420.0, "a moldura acompanha a folha");
        assert!(d.visivel(d.entidade(id).unwrap()), "o que foi desenhado segue a folha que mudou de nome");
        assert!(d.desfazer());
        assert!(d.layouts() == inicio && d.aba() == Some("Layout 1") && d.visivel(d.entidade(id).unwrap()));
        assert!(d.refazer() && d.aba() == Some("Planta") && d.visivel(d.entidade(id).unwrap()));
        d.layout_apagar("Planta").unwrap();
        assert!(d.aba().is_none() && d.entidade(id).is_none() && d.entidades().len() == 1);
        assert_eq!(d.layout_apagar("Layout 2"), Err("papel.ultimo"));
        assert!(d.desfazer() && d.abrir_aba(Some("Planta")) && d.visivel(d.entidade(id).unwrap()));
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
