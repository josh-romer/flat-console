use color_eyre::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::{
    style::Stylize,
    text::Line,
    widgets::{Block, Paragraph},
    DefaultTerminal, Frame,
};

fn main() -> Result<()> {
    color_eyre::install()?;
    let terminal = ratatui::init();
    let result = App::default().run(terminal);
    ratatui::restore();
    result
}

#[derive(Debug, Default)]
struct App {
    running: bool,
}

impl App {
    /// Run the application's main loop until the user quits.
    fn run(mut self, mut terminal: DefaultTerminal) -> Result<()> {
        self.running = true;
        while self.running {
            terminal.draw(|frame| self.render(frame))?;
            self.handle_events()?;
        }
        Ok(())
    }

    fn render(&self, frame: &mut Frame) {
        let title = Line::from("flat-console").bold().blue().centered();
        let body = Paragraph::new("Hello, ratatui! Press 'q' or Esc to quit.")
            .centered()
            .block(Block::bordered().title(title));
        frame.render_widget(body, frame.area());
    }

    /// Block until the next event and update state accordingly.
    fn handle_events(&mut self) -> Result<()> {
        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => self.running = false,
                    _ => {}
                }
            }
        }
        Ok(())
    }
}
