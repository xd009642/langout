#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Japanese,
    Spanish,
    French,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::Japanese, Self::Spanish, Self::French];
    pub fn name(self) -> &'static str {
        match self {
            Self::Japanese => "Japanese",
            Self::Spanish => "Spanish",
            Self::French => "French",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    Restaurant,
    Hotel,
}

impl Scenario {
    pub fn title(self) -> &'static str {
        match self {
            Self::Restaurant => "A table for one",
            Self::Hotel => "A change of plans",
        }
    }
    pub fn brief(self) -> &'static str {
        match self {
            Self::Restaurant => {
                "You are ordering dinner. You have a gluten allergy: explain it, ask which dishes are suitable, then place your order."
            }
            Self::Hotel => {
                "You arrive at your hotel a day early. Ask for a room tonight, check the price, then confirm the booking."
            }
        }
    }
    pub fn goals(self) -> [&'static str; 3] {
        match self {
            Self::Restaurant => [
                "Explain your gluten allergy",
                "Ask about suitable dishes",
                "Choose a dish and order",
            ],
            Self::Hotel => [
                "Ask for a room tonight",
                "Check the nightly price",
                "Confirm your booking",
            ],
        }
    }
    pub fn target_brief(self, language: Language) -> &'static str {
        match (self, language) {
            (Self::Restaurant, Language::Japanese) => {
                "レストランで夕食を注文します。グルテンアレルギーがあることを伝え、食べられる料理を聞いてから注文してください。"
            }
            (Self::Restaurant, Language::Spanish) => {
                "Vas a cenar en un restaurante. Tienes alergia al gluten. Explícalo, pregunta qué platos puedes comer y haz tu pedido."
            }
            (Self::Restaurant, Language::French) => {
                "Vous commandez au restaurant. Vous avez une allergie au gluten. Expliquez-la, demandez quels plats conviennent et passez commande."
            }
            (Self::Hotel, Language::Japanese) => {
                "ホテルに一日早く着きました。今夜泊まれる部屋があるか聞き、料金を確認してから予約してください。"
            }
            (Self::Hotel, Language::Spanish) => {
                "Llegas al hotel un día antes de lo previsto. Pide una habitación para esta noche, pregunta el precio y confirma la reserva."
            }
            (Self::Hotel, Language::French) => {
                "Vous arrivez à l’hôtel un jour plus tôt. Demandez une chambre pour ce soir, vérifiez le prix et confirmez la réservation."
            }
        }
    }
    pub fn turns(self, language: Language) -> [Turn; 3] {
        let lines = match (self, language) {
            (Self::Restaurant, Language::Japanese) => [
                (
                    "いらっしゃいませ。何かアレルギーはありますか？",
                    "Welcome. Do you have any allergies?",
                    "グルテンアレルギーがあります。",
                ),
                (
                    "教えてくださってありがとうございます。何かご質問はありますか？",
                    "Thank you for telling me. Do you have any questions?",
                    "グルテンが入っていない料理はどれですか？",
                ),
                (
                    "焼き魚とサラダにはグルテンが入っていません。どちらになさいますか？",
                    "The grilled fish and salad are gluten-free. Which would you like?",
                    "焼き魚をお願いします。ありがとうございます。",
                ),
            ],
            (Self::Restaurant, Language::Spanish) => [
                (
                    "Buenas noches. ¿Tiene alguna alergia?",
                    "Good evening. Do you have any allergies?",
                    "Sí, tengo alergia al gluten.",
                ),
                (
                    "Gracias por avisarnos. ¿Tiene alguna pregunta sobre el menú?",
                    "Thanks for letting us know. Any questions about the menu?",
                    "¿Qué platos no llevan gluten?",
                ),
                (
                    "El pescado a la plancha y la ensalada no llevan gluten. ¿Qué desea pedir?",
                    "The grilled fish and salad are gluten-free. What would you like?",
                    "Quisiera el pescado a la plancha, por favor.",
                ),
            ],
            (Self::Restaurant, Language::French) => [
                (
                    "Bonsoir. Avez-vous des allergies alimentaires ?",
                    "Good evening. Do you have any food allergies?",
                    "Oui, je suis allergique au gluten.",
                ),
                (
                    "Merci de nous prévenir. Avez-vous des questions sur le menu ?",
                    "Thanks for letting us know. Any questions about the menu?",
                    "Quels plats sont sans gluten ?",
                ),
                (
                    "Le poisson grillé et la salade sont sans gluten. Que souhaitez-vous commander ?",
                    "The grilled fish and salad are gluten-free. What would you like?",
                    "Je voudrais le poisson grillé, s’il vous plaît.",
                ),
            ],
            (Self::Hotel, Language::Japanese) => [
                (
                    "こんばんは。ご予約はありますか？",
                    "Good evening. Do you have a reservation?",
                    "一日早く着きました。今夜空いている部屋はありますか？",
                ),
                (
                    "はい、シングルルームがございます。",
                    "Yes, we have a single room available.",
                    "一泊いくらですか？",
                ),
                (
                    "一泊一万円です。ご予約なさいますか？",
                    "It is 10,000 yen per night. Would you like to book?",
                    "はい、お願いします。一泊予約したいです。",
                ),
            ],
            (Self::Hotel, Language::Spanish) => [
                (
                    "Buenas noches. ¿Tiene una reserva?",
                    "Good evening. Do you have a reservation?",
                    "He llegado un día antes. ¿Tiene una habitación para esta noche?",
                ),
                (
                    "Sí, tenemos una habitación individual disponible.",
                    "Yes, we have a single room available.",
                    "¿Cuánto cuesta por noche?",
                ),
                (
                    "Son ochenta euros por noche. ¿Quiere reservarla?",
                    "It is 80 euros per night. Would you like to book?",
                    "Sí, quisiera reservarla para esta noche, por favor.",
                ),
            ],
            (Self::Hotel, Language::French) => [
                (
                    "Bonsoir. Avez-vous une réservation ?",
                    "Good evening. Do you have a reservation?",
                    "Je suis arrivé un jour plus tôt. Avez-vous une chambre pour ce soir ?",
                ),
                (
                    "Oui, nous avons une chambre simple disponible.",
                    "Yes, we have a single room available.",
                    "Quel est le prix par nuit ?",
                ),
                (
                    "C’est quatre-vingts euros par nuit. Souhaitez-vous réserver ?",
                    "It is 80 euros per night. Would you like to book?",
                    "Oui, je voudrais réserver pour ce soir, s’il vous plaît.",
                ),
            ],
        };
        lines.map(|(prompt, translation, example)| Turn {
            prompt,
            translation,
            example,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Turn {
    pub prompt: &'static str,
    pub translation: &'static str,
    pub example: &'static str,
}

pub fn scene(settings: &crate::session::Settings) -> Result<crate::session::Scene, String> {
    if settings.native.trim().to_lowercase() != "english" {
        return Err(
            "The offline demo has English briefs. Turn off demo mode for other native languages."
                .into(),
        );
    }
    let language = Language::ALL.into_iter().find(|l| l.name().eq_ignore_ascii_case(settings.target.trim()))
        .ok_or("The offline demo supports Japanese, Spanish and French. Live mode supports other languages.")?;
    let scenario = if settings.scenario.to_lowercase().contains("hotel") {
        Scenario::Hotel
    } else if settings.scenario.to_lowercase().contains("restaurant") {
        Scenario::Restaurant
    } else {
        return Err("The offline demo supports restaurant or hotel scenarios. Use live mode for other templates.".into());
    };
    let opening = partner(settings, 0)?;
    Ok(crate::session::Scene {
        title: scenario.title().into(),
        brief_native: scenario.brief().into(),
        brief_target: scenario.target_brief(language).into(),
        partner_context: match scenario {
            Scenario::Restaurant => "You are a restaurant server. Grilled fish and salad are available without wheat ingredients.",
            Scenario::Hotel => "You are a hotel receptionist. A single room is available tonight.",
        }.into(),
        resolved_scenario: scenario.brief().into(),
        variables: std::collections::BTreeMap::new(),
        voice_profile: None,
        goals: scenario.goals().map(str::to_owned).into(),
        opening,
    })
}

pub fn partner(
    settings: &crate::session::Settings,
    index: usize,
) -> Result<crate::session::Partner, String> {
    let language = Language::ALL
        .into_iter()
        .find(|l| l.name().eq_ignore_ascii_case(settings.target.trim()))
        .ok_or("Unsupported demo language")?;
    let scenario = if settings.scenario.to_lowercase().contains("hotel") {
        Scenario::Hotel
    } else {
        Scenario::Restaurant
    };
    let turn = scenario.turns(language)[index];
    Ok(crate::session::Partner {
        text: turn.prompt.into(),
        translation: turn.translation.into(),
        hint: turn.example.into(),
        completed_goals: Vec::new(),
        done: false,
    })
}
