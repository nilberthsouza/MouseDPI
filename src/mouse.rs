//! Conversa HID++ 2.0 com um mouse Logitech ligado a um receptor sem fio.
//!
//! O sensor deste mouse é fixo em 1000 DPI. O que ele permite mudar é a escala
//! do movimento (recurso 0x2205), aplicada dentro do próprio mouse:
//! 256 = 1,0x. O "DPI efetivo" é o DPI do sensor multiplicado por essa escala.

use hidapi::{HidApi, HidDevice};
use std::time::{Duration, Instant};

pub const SENSOR_DPI: u32 = 1000;
const SCALE_ONE: u32 = 256;
const SCALE_MIN: u32 = 0x002E;
const SCALE_MAX: u32 = 0x01FF;

const LOGITECH: u16 = 0x046D;
const FEATURE_POINTER_SCALE: u16 = 0x2205;
const SOFTWARE_ID: u8 = 0x0A;

pub fn dpi_to_scale(dpi: u32) -> u16 {
    ((dpi * SCALE_ONE + SENSOR_DPI / 2) / SENSOR_DPI).clamp(SCALE_MIN, SCALE_MAX) as u16
}

/// Arredonda para dezenas, para 205/256 aparecer como 800 e não 801.
pub fn scale_to_dpi(scale: u16) -> u32 {
    (u32::from(scale) * SENSOR_DPI / SCALE_ONE + 5) / 10 * 10
}

pub struct Mouse {
    short: HidDevice,
    long: HidDevice,
    device: u8,
    feature: u8,
}

impl Mouse {
    /// Procura, em cada receptor, um mouse acordado que aceite a escala.
    pub fn find() -> Option<Mouse> {
        let api = HidApi::new().ok()?;
        let interfaces = |usage: u16| {
            api.device_list().filter(move |d| {
                d.vendor_id() == LOGITECH && d.usage_page() == 0xFF00 && d.usage() == usage
            })
        };
        for info in interfaces(1) {
            // As coleções curta e longa do mesmo receptor só diferem no "ColNN".
            let Some(long_info) = interfaces(2).find(|l| {
                l.product_id() == info.product_id() && l.interface_number() == info.interface_number()
            }) else {
                continue;
            };
            let (Ok(short), Ok(long)) = (info.open_device(&api), long_info.open_device(&api)) else {
                continue;
            };
            let mut mouse = Mouse { short, long, device: 0, feature: 0 };
            for device in 1..=6 {
                mouse.device = device;
                // Root.getFeature: devolve 0 quando o aparelho não tem o recurso.
                let [high, low] = FEATURE_POINTER_SCALE.to_be_bytes();
                match mouse.request(0, 0, [high, low, 0]) {
                    Some(reply) if reply[0] != 0 => {
                        mouse.feature = reply[0];
                        return Some(mouse);
                    }
                    _ => {}
                }
            }
        }
        None
    }

    pub fn dpi(&self) -> Option<u32> {
        let reply = self.request(self.feature, 0, [0, 0, 0])?;
        Some(scale_to_dpi(u16::from_be_bytes([reply[0], reply[1]])))
    }

    pub fn set_dpi(&self, dpi: u32) -> Option<()> {
        let [high, low] = dpi_to_scale(dpi).to_be_bytes();
        self.request(self.feature, 1, [high, low, 0]).map(|_| ())
    }

    /// Envia um pedido curto e devolve os parâmetros da resposta.
    /// `None` significa erro, mouse dormindo ou desligado.
    fn request(&self, feature: u8, function: u8, params: [u8; 3]) -> Option<Vec<u8>> {
        let address = (function << 4) | SOFTWARE_ID;
        let message = [0x10, self.device, feature, address, params[0], params[1], params[2]];
        self.short.write(&message).ok()?;

        let deadline = Instant::now() + Duration::from_millis(600);
        let mut buffer = [0u8; 32];
        while Instant::now() < deadline {
            for hid in [&self.short, &self.long] {
                let length = hid.read_timeout(&mut buffer, 10).ok()?;
                if length < 7 || buffer[1] != self.device {
                    continue;
                }
                if buffer[2] == feature && buffer[3] == address {
                    return Some(buffer[4..length].to_vec());
                }
                // 0x8F (HID++ 1.0) e 0xFF (HID++ 2.0) são respostas de erro.
                if matches!(buffer[2], 0x8F | 0xFF) && buffer[3] == feature && buffer[4] == address {
                    return None;
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converte_ida_e_volta() {
        for dpi in [200, 400, 600, 800, 1000, 1200, 1400, 1600, 1800, 2000] {
            assert_eq!(scale_to_dpi(dpi_to_scale(dpi)), dpi);
        }
    }

    #[test]
    fn respeita_os_limites_do_mouse() {
        assert_eq!(u32::from(dpi_to_scale(1)), SCALE_MIN);
        assert_eq!(u32::from(dpi_to_scale(9000)), SCALE_MAX);
    }

    /// Precisa do mouse acordado: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn altera_o_mouse_de_verdade_e_restaura() {
        let mouse = Mouse::find().expect("mexa o mouse e tente de novo");
        let original = mouse.dpi().expect("leitura");
        for dpi in [400, 1600, 2000] {
            mouse.set_dpi(dpi).expect("escrita");
            assert_eq!(mouse.dpi(), Some(dpi));
        }
        mouse.set_dpi(original).expect("restaurar");
        assert_eq!(mouse.dpi(), Some(original));
    }
}
