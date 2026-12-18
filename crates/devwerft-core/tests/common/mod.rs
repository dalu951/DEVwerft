//! Gemeinsame Test-Helfer: ein HTTP-Fake, der vorbereitete Antworten liefert
//! und alle Anfragen mitschreibt.

use std::cell::RefCell;

use devwerft_core::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse};

#[derive(Default)]
pub struct FakeHttp {
    responses: RefCell<Vec<HttpResponse>>,
    pub requests: RefCell<Vec<HttpRequest>>,
}

impl FakeHttp {
    pub fn with(responses: Vec<(u16, &str)>) -> Self {
        let responses = responses
            .into_iter()
            .rev()
            .map(|(status, body)| HttpResponse {
                status,
                body: body.to_string(),
            })
            .collect();
        Self {
            responses: RefCell::new(responses),
            requests: RefCell::default(),
        }
    }

    pub fn request(&self, index: usize) -> HttpRequest {
        self.requests.borrow()[index].clone()
    }
}

impl HttpClient for FakeHttp {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        self.requests.borrow_mut().push(request);
        self.responses
            .borrow_mut()
            .pop()
            .ok_or_else(|| ForgeError::Network("keine Antwort vorbereitet".into()))
    }
}
