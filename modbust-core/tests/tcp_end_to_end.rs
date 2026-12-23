//! Drives the real libmodbus TCP transport against the in-process simulator.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use modbust_core::Error;
use modbust_core::function::{
    ReadCoils, ReadDiscreteInputs, ReadHoldingRegisters, ReadInputRegisters,
    ReadWriteMultipleRegisters, Request, Response, WriteMultipleCoils, WriteMultipleRegisters,
    WriteSingleCoil, WriteSingleRegister,
};
use modbust_core::session::Session;
use modbust_core::transport::{ModbusException, TcpParams, TransportError};
use modbust_sim::{SimConfig, Simulator};

fn params(simulator: &Simulator) -> TcpParams {
    let addr = simulator.local_addr();
    TcpParams::new(addr.ip().to_string(), addr.port())
        .with_response_timeout(Duration::from_millis(300))
}

fn start(config: SimConfig) -> Simulator {
    Simulator::start("127.0.0.1:0", config).expect("simulator should start")
}

async fn read(
    session: &Session,
    unit: u8,
    start: u16,
    quantity: u16,
) -> modbust_core::Result<Vec<bool>> {
    let exchange = session
        .execute(unit, ReadCoils::new(start, quantity).unwrap())
        .await?;
    assert!(matches!(exchange.response, Response::Coils(_)));
    let values = exchange.response.bits().unwrap();
    assert_eq!(values.start(), start);
    Ok(values.values().to_vec())
}

async fn read_inputs(
    session: &Session,
    unit: u8,
    start: u16,
    quantity: u16,
) -> modbust_core::Result<Vec<bool>> {
    let exchange = session
        .execute(unit, ReadDiscreteInputs::new(start, quantity).unwrap())
        .await?;
    assert!(matches!(exchange.response, Response::DiscreteInputs(_)));
    let values = exchange.response.bits().unwrap();
    assert_eq!(values.start(), start);
    Ok(values.values().to_vec())
}

async fn read_registers(
    session: &Session,
    unit: u8,
    start: u16,
    quantity: u16,
) -> modbust_core::Result<Vec<u16>> {
    let exchange = session
        .execute(unit, ReadHoldingRegisters::new(start, quantity).unwrap())
        .await?;
    assert!(matches!(exchange.response, Response::HoldingRegisters(_)));
    let values = exchange.response.registers().unwrap();
    assert_eq!(values.start(), start);
    Ok(values.values().to_vec())
}

async fn read_input_registers(
    session: &Session,
    unit: u8,
    start: u16,
    quantity: u16,
) -> modbust_core::Result<Vec<u16>> {
    let exchange = session
        .execute(unit, ReadInputRegisters::new(start, quantity).unwrap())
        .await?;
    assert!(matches!(exchange.response, Response::InputRegisters(_)));
    let values = exchange.response.registers().unwrap();
    assert_eq!(values.start(), start);
    Ok(values.values().to_vec())
}

#[tokio::test]
async fn reads_input_registers_from_slave() {
    let simulator = start(SimConfig::default());
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    let expected = simulator.input_registers();

    assert_eq!(
        read_input_registers(&session, 1, 0, 10).await.unwrap(),
        &expected[0..10]
    );
    assert_eq!(
        read_input_registers(&session, 1, 13, 21).await.unwrap(),
        &expected[13..34]
    );

    simulator.set_input_register(1, 0xBEEF);
    simulator.set_input_register(2, 0x0001);
    let updated = read_input_registers(&session, 1, 0, 4).await.unwrap();
    assert_eq!(updated, [expected[0], 0xBEEF, 0x0001, expected[3]]);
}

#[tokio::test]
async fn input_register_bytes_are_big_endian() {
    let simulator = start(SimConfig {
        input_registers: vec![0x1234, 0xFF00, 0x00FF, 0x8001],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    assert_eq!(
        read_input_registers(&session, 1, 0, 4).await.unwrap(),
        [0x1234, 0xFF00, 0x00FF, 0x8001]
    );
}

#[tokio::test]
async fn reads_maximum_input_register_quantity_and_reports_overruns() {
    let simulator = start(SimConfig {
        input_registers: modbust_sim::default_input_register_pattern(512),
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    let values = read_input_registers(&session, 1, 100, ReadInputRegisters::MAX_QUANTITY)
        .await
        .unwrap();
    assert_eq!(values, &simulator.input_registers()[100..225]);

    let result = read_input_registers(&session, 1, 500, 20).await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::IllegalDataAddress
        )))
    ));
    // The link survives the exception.
    assert!(read_input_registers(&session, 1, 0, 1).await.is_ok());
}

#[tokio::test]
async fn input_and_holding_registers_are_separate_tables() {
    // The holding table is longer, so an address is valid for one function only.
    let simulator = start(SimConfig {
        holding_registers: vec![0x1111; 32],
        input_registers: vec![0x2222; 8],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    assert_eq!(
        read_input_registers(&session, 1, 0, 8).await.unwrap(),
        [0x2222; 8]
    );
    assert_eq!(
        read_registers(&session, 1, 0, 8).await.unwrap(),
        [0x1111; 8]
    );
    assert!(read_input_registers(&session, 1, 8, 8).await.is_err());
    assert_eq!(
        read_registers(&session, 1, 8, 8).await.unwrap(),
        [0x1111; 8]
    );
}

#[tokio::test]
async fn reads_holding_registers_from_slave() {
    let simulator = start(SimConfig::default());
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    let expected = simulator.holding_registers();

    assert_eq!(
        read_registers(&session, 1, 0, 10).await.unwrap(),
        &expected[0..10]
    );
    assert_eq!(
        read_registers(&session, 1, 13, 21).await.unwrap(),
        &expected[13..34]
    );

    simulator.set_holding_register(1, 0xBEEF);
    simulator.set_holding_register(2, 0x0001);
    let updated = read_registers(&session, 1, 0, 4).await.unwrap();
    assert_eq!(updated, [expected[0], 0xBEEF, 0x0001, expected[3]]);
}

#[tokio::test]
async fn register_bytes_are_big_endian() {
    let simulator = start(SimConfig {
        // Distinct high and low bytes: a swapped byte order cannot go unnoticed.
        holding_registers: vec![0x1234, 0xFF00, 0x00FF, 0x8001],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    assert_eq!(
        read_registers(&session, 1, 0, 4).await.unwrap(),
        [0x1234, 0xFF00, 0x00FF, 0x8001]
    );
}

#[tokio::test]
async fn reads_maximum_register_quantity_and_reports_overruns() {
    let simulator = start(SimConfig {
        holding_registers: modbust_sim::default_register_pattern(512),
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    let values = read_registers(&session, 1, 100, ReadHoldingRegisters::MAX_QUANTITY)
        .await
        .unwrap();
    assert_eq!(values, &simulator.holding_registers()[100..225]);

    let result = read_registers(&session, 1, 500, 20).await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::IllegalDataAddress
        )))
    ));
    // The link survives the exception.
    assert!(read_registers(&session, 1, 0, 1).await.is_ok());
}

#[tokio::test]
async fn registers_and_bit_tables_are_separate() {
    let simulator = start(SimConfig {
        coils: vec![true; 8],
        discrete_inputs: vec![true; 8],
        holding_registers: vec![0; 8],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    assert_eq!(read_registers(&session, 1, 0, 8).await.unwrap(), [0; 8]);
    assert_eq!(read(&session, 1, 0, 8).await.unwrap(), [true; 8]);
}

#[tokio::test]
async fn reads_discrete_inputs_from_slave() {
    let simulator = start(SimConfig::default());
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    let expected = simulator.discrete_inputs();

    assert_eq!(
        read_inputs(&session, 1, 0, 10).await.unwrap(),
        &expected[0..10]
    );
    assert_eq!(
        read_inputs(&session, 1, 13, 21).await.unwrap(),
        &expected[13..34]
    );

    simulator.set_discrete_input(1, true);
    simulator.set_discrete_input(2, false);
    let updated = read_inputs(&session, 1, 0, 4).await.unwrap();
    assert_eq!(updated, [expected[0], true, false, expected[3]]);
}

#[tokio::test]
async fn coils_and_discrete_inputs_are_separate_tables() {
    let simulator = start(SimConfig {
        coils: vec![true; 32],
        discrete_inputs: vec![false; 32],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    assert_eq!(read(&session, 1, 0, 32).await.unwrap(), vec![true; 32]);
    assert_eq!(
        read_inputs(&session, 1, 0, 32).await.unwrap(),
        vec![false; 32]
    );
}

#[tokio::test]
async fn reads_maximum_discrete_inputs() {
    let simulator = start(SimConfig {
        discrete_inputs: modbust_sim::default_input_pattern(4096),
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    let values = read_inputs(&session, 1, 100, ReadDiscreteInputs::MAX_QUANTITY)
        .await
        .unwrap();
    assert_eq!(values, &simulator.discrete_inputs()[100..2100]);
}

#[tokio::test]
async fn discrete_input_exception_does_not_break_the_link() {
    // The input table is shorter than the coil table, so the same address is
    // valid for one function and illegal for the other.
    let simulator = start(SimConfig {
        coils: vec![false; 64],
        discrete_inputs: vec![true; 16],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let result = read_inputs(&session, 1, 10, 10).await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::IllegalDataAddress
        )))
    ));
    assert_eq!(read(&session, 1, 10, 10).await.unwrap(), vec![false; 10]);
    assert_eq!(
        read_inputs(&session, 1, 0, 16).await.unwrap(),
        vec![true; 16]
    );
}

#[tokio::test]
async fn reads_coils_from_slave() {
    let simulator = start(SimConfig::default());
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    let expected = simulator.coils();

    assert_eq!(read(&session, 1, 0, 10).await.unwrap(), &expected[0..10]);
    assert_eq!(read(&session, 1, 13, 21).await.unwrap(), &expected[13..34]);

    simulator.set_coil(1, true);
    simulator.set_coil(3, false);
    let updated = read(&session, 1, 0, 4).await.unwrap();
    assert_eq!(updated, [expected[0], true, expected[2], false]);
}

#[tokio::test]
async fn reads_maximum_quantity() {
    let simulator = start(SimConfig {
        coils: modbust_sim::default_pattern(4096),
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    let values = read(&session, 1, 100, ReadCoils::MAX_QUANTITY)
        .await
        .unwrap();
    assert_eq!(values, &simulator.coils()[100..2100]);
}

#[tokio::test]
async fn reports_slave_exceptions() {
    let simulator = start(SimConfig {
        coils: vec![false; 16],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let result = read(&session, 1, 10, 10).await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::IllegalDataAddress
        )))
    ));

    // An exception does not break the link.
    assert_eq!(read(&session, 1, 0, 16).await.unwrap(), vec![false; 16]);
}

#[tokio::test]
async fn times_out_when_unit_does_not_answer_and_recovers() {
    let simulator = start(SimConfig {
        unit_id: Some(5),
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let result = read(&session, 9, 0, 8).await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Timeout))
    ));

    assert_eq!(
        read(&session, 5, 0, 8).await.unwrap(),
        &simulator.coils()[0..8]
    );
}

#[tokio::test]
async fn late_response_is_not_mistaken_for_next_answer() {
    let simulator = start(SimConfig {
        response_delay: Duration::from_millis(450),
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let first = read(&session, 1, 0, 8).await;
    assert!(matches!(
        first,
        Err(Error::Transport(TransportError::Timeout))
    ));

    // Let the late answer arrive; whatever the next outcome is, it must not be
    // the stale frame decoded as a valid response for a different request.
    tokio::time::sleep(Duration::from_millis(300)).await;
    if let Ok(values) = read(&session, 1, 100, 3).await {
        assert_eq!(values, &simulator.coils()[100..103]);
    }
}

#[tokio::test]
async fn connect_refused() {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let result = Session::connect_tcp(
        TcpParams::new("127.0.0.1", port).with_response_timeout(Duration::from_millis(300)),
    )
    .await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Connect { .. }))
    ));
}

#[tokio::test]
async fn session_closes_when_slave_goes_away() {
    let simulator = start(SimConfig::default());
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();
    assert!(read(&session, 1, 0, 1).await.is_ok());

    drop(simulator);

    let after = read(&session, 1, 0, 1).await;
    assert!(after.is_err());
}

#[tokio::test]
async fn writes_a_coil_on_the_slave_and_reads_it_back() {
    let simulator = start(SimConfig {
        coils: vec![false; 32],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let exchange = session
        .execute(1, WriteSingleCoil::new(7, true))
        .await
        .unwrap();
    assert_eq!(
        exchange.response,
        Response::CoilWritten(WriteSingleCoil::new(7, true))
    );
    assert!(simulator.coils()[7]);
    assert_eq!(simulator.coils().iter().filter(|&&on| on).count(), 1);
    assert_eq!(read(&session, 1, 6, 3).await.unwrap(), [false, true, false]);

    session
        .execute(1, WriteSingleCoil::new(7, false))
        .await
        .unwrap();
    assert!(!simulator.coils()[7]);
}

#[tokio::test]
async fn writes_a_register_on_the_slave_and_reads_it_back() {
    let simulator = start(SimConfig {
        holding_registers: vec![0; 16],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let exchange = session
        .execute(1, WriteSingleRegister::new(4, 0xBEEF))
        .await
        .unwrap();
    assert_eq!(
        exchange.response,
        Response::RegisterWritten(WriteSingleRegister::new(4, 0xBEEF))
    );
    assert_eq!(simulator.holding_registers()[4], 0xBEEF);
    assert_eq!(
        simulator
            .holding_registers()
            .iter()
            .filter(|&&v| v != 0)
            .count(),
        1
    );
    assert_eq!(
        read_registers(&session, 1, 3, 3).await.unwrap(),
        [0, 0xBEEF, 0]
    );

    // Input registers are a different table and stay untouched.
    assert_eq!(
        simulator.input_registers(),
        modbust_sim::default_input_register_pattern(1024)
    );
}

#[tokio::test]
async fn a_rejected_register_write_is_an_exception_and_changes_nothing() {
    let simulator = start(SimConfig {
        holding_registers: vec![7; 16],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let result = session.execute(1, WriteSingleRegister::new(16, 1)).await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::IllegalDataAddress
        )))
    ));
    assert_eq!(simulator.holding_registers(), vec![7; 16]);

    // An exception does not break the link.
    session
        .execute(1, WriteSingleRegister::new(15, 1))
        .await
        .unwrap();
    assert_eq!(simulator.holding_registers()[15], 1);
}

#[tokio::test]
async fn writes_a_block_of_coils_and_reads_it_back() {
    let simulator = start(SimConfig {
        coils: vec![false; 4096],
        ..SimConfig::default()
    });
    let discrete_inputs = simulator.discrete_inputs();
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    // Ten coils, which is a whole byte and part of another.
    let pattern: Vec<bool> = "1011001110".chars().map(|c| c == '1').collect();
    let write = WriteMultipleCoils::new(19, pattern.clone()).unwrap();
    let exchange = session.execute(1, write.clone()).await.unwrap();
    assert_eq!(exchange.response, Response::CoilsWritten(write));
    assert_eq!(read(&session, 1, 19, 10).await.unwrap(), pattern);
    // The neighbours were not touched.
    assert!(!read(&session, 1, 18, 1).await.unwrap()[0]);
    assert!(!read(&session, 1, 29, 1).await.unwrap()[0]);
    assert_eq!(simulator.coils().iter().filter(|&&on| on).count(), 6);

    // The most a request can carry, ending on the last coil of the table.
    let all_on = vec![true; usize::from(WriteMultipleCoils::MAX_QUANTITY)];
    session
        .execute(1, WriteMultipleCoils::new(2128, all_on.clone()).unwrap())
        .await
        .unwrap();
    assert_eq!(read(&session, 1, 2128, 1968).await.unwrap(), all_on);

    // Discrete inputs are a different table and stay untouched.
    assert_eq!(simulator.discrete_inputs(), discrete_inputs);
}

#[tokio::test]
async fn a_rejected_coil_block_write_is_an_exception_and_changes_nothing() {
    let simulator = start(SimConfig {
        coils: vec![false; 16],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    // The last coil is out of range, so none of the block may be applied.
    let result = session
        .execute(1, WriteMultipleCoils::new(14, vec![true; 3]).unwrap())
        .await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::IllegalDataAddress
        )))
    ));
    assert_eq!(simulator.coils(), vec![false; 16]);

    // An exception does not break the link.
    session
        .execute(1, WriteMultipleCoils::new(14, vec![true; 2]).unwrap())
        .await
        .unwrap();
    assert_eq!(&simulator.coils()[13..], [false, true, true]);
}

#[tokio::test]
async fn writes_a_block_of_registers_and_reads_it_back() {
    let simulator = start(SimConfig {
        holding_registers: vec![0; 256],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let write = WriteMultipleRegisters::new(10, vec![0x000A, 0x0102, 0xBEEF]).unwrap();
    let exchange = session.execute(1, write.clone()).await.unwrap();
    assert_eq!(exchange.response, Response::RegistersWritten(write));
    assert_eq!(
        read_registers(&session, 1, 9, 5).await.unwrap(),
        [0, 0x000A, 0x0102, 0xBEEF, 0]
    );
    assert_eq!(
        simulator
            .holding_registers()
            .iter()
            .filter(|&&v| v != 0)
            .count(),
        3
    );

    // The most a request can carry, ending on the last register of the table.
    let values: Vec<u16> = (1..=WriteMultipleRegisters::MAX_QUANTITY).collect();
    session
        .execute(1, WriteMultipleRegisters::new(133, values.clone()).unwrap())
        .await
        .unwrap();
    assert_eq!(read_registers(&session, 1, 133, 123).await.unwrap(), values);

    // Input registers are a different table and stay untouched.
    assert_eq!(
        simulator.input_registers(),
        modbust_sim::default_input_register_pattern(1024)
    );
}

#[tokio::test]
async fn a_rejected_block_write_is_an_exception_and_changes_nothing() {
    let simulator = start(SimConfig {
        holding_registers: vec![7; 16],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    // The last register is out of range, so none of the block may be applied.
    let result = session
        .execute(1, WriteMultipleRegisters::new(14, vec![1, 2, 3]).unwrap())
        .await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::IllegalDataAddress
        )))
    ));
    assert_eq!(simulator.holding_registers(), vec![7; 16]);

    // An exception does not break the link.
    session
        .execute(1, WriteMultipleRegisters::new(14, vec![1, 2]).unwrap())
        .await
        .unwrap();
    assert_eq!(&simulator.holding_registers()[13..], [7, 1, 2]);
}

#[tokio::test]
async fn writes_registers_and_reads_back_in_one_transaction() {
    let simulator = start(SimConfig {
        holding_registers: (0..256).collect(),
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    // The read overlaps the write and so shows the new values.
    let request = ReadWriteMultipleRegisters::new(8, 6, 10, vec![0xAAAA, 0xBBBB]).unwrap();
    let exchange = session.execute(1, request).await.unwrap();
    let Response::RegistersExchanged(exchanged) = &exchange.response else {
        panic!("unexpected response {:?}", exchange.response);
    };
    assert_eq!(exchanged.written(), [0xAAAA, 0xBBBB]);
    assert_eq!(exchanged.read().start(), 8);
    assert_eq!(exchanged.read().values(), [8, 9, 0xAAAA, 0xBBBB, 12, 13]);
    assert_eq!(
        &simulator.holding_registers()[9..13],
        [9, 0xAAAA, 0xBBBB, 12]
    );

    // Disjoint blocks, the largest of each, the write ending on the last register.
    let values: Vec<u16> = (1..=ReadWriteMultipleRegisters::MAX_WRITE_QUANTITY).collect();
    let request = ReadWriteMultipleRegisters::new(
        0,
        ReadWriteMultipleRegisters::MAX_READ_QUANTITY,
        135,
        values.clone(),
    )
    .unwrap();
    let exchange = session.execute(1, request).await.unwrap();
    assert_eq!(exchange.response.registers().unwrap().len(), 125);
    assert_eq!(read_registers(&session, 1, 135, 121).await.unwrap(), values);
}

#[tokio::test]
async fn a_rejected_read_write_is_an_exception_and_changes_nothing() {
    let simulator = start(SimConfig {
        holding_registers: vec![7; 16],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    // The write fits and the read does not, so the write may not happen either.
    let result = session
        .execute(
            1,
            ReadWriteMultipleRegisters::new(15, 2, 0, vec![1, 2]).unwrap(),
        )
        .await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::IllegalDataAddress
        )))
    ));
    assert_eq!(simulator.holding_registers(), vec![7; 16]);

    // An exception does not break the link.
    session
        .execute(
            1,
            ReadWriteMultipleRegisters::new(0, 1, 1, vec![9]).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(&simulator.holding_registers()[..3], [7, 9, 7]);
}

#[tokio::test]
async fn writes_the_first_and_last_coil() {
    let simulator = start(SimConfig {
        coils: vec![false; 65536],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    for address in [0, 65535] {
        session
            .execute(1, WriteSingleCoil::new(address, true))
            .await
            .unwrap();
        assert!(simulator.coils()[usize::from(address)]);
    }
}

#[tokio::test]
async fn writing_other_coils_leaves_the_other_tables_alone() {
    let simulator = start(SimConfig {
        coils: vec![false; 16],
        discrete_inputs: vec![false; 16],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    session
        .execute(1, WriteSingleCoil::new(3, true))
        .await
        .unwrap();

    assert_eq!(simulator.discrete_inputs(), vec![false; 16]);
}

#[tokio::test]
async fn a_rejected_write_is_an_exception_and_changes_nothing() {
    let simulator = start(SimConfig {
        coils: vec![false; 16],
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let result = session.execute(1, WriteSingleCoil::new(16, true)).await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::IllegalDataAddress
        )))
    ));
    assert_eq!(simulator.coils(), vec![false; 16]);

    // An exception does not break the link.
    session
        .execute(1, WriteSingleCoil::new(15, true))
        .await
        .unwrap();
    assert!(simulator.coils()[15]);
}

#[tokio::test]
async fn a_write_to_a_silent_unit_times_out_and_the_link_recovers() {
    let simulator = start(SimConfig {
        coils: vec![false; 16],
        unit_id: Some(5),
        ..SimConfig::default()
    });
    let session = Session::connect_tcp(params(&simulator)).await.unwrap();

    let result = session.execute(9, WriteSingleCoil::new(1, true)).await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Timeout))
    ));
    assert!(!simulator.coils()[1]);

    session
        .execute(5, WriteSingleCoil::new(1, true))
        .await
        .unwrap();
    assert!(simulator.coils()[1]);
}

/// Accepts one connection, records the MBAP protocol id, unit id and PDU of
/// `count` requests, and answers each with exception 04.
fn capture_requests(listener: TcpListener, count: usize) -> Vec<(u16, u8, Vec<u8>)> {
    let (mut stream, _) = listener.accept().unwrap();
    (0..count)
        .map(|_| {
            let mut header = [0u8; 7];
            stream.read_exact(&mut header).unwrap();
            let length = usize::from(u16::from_be_bytes([header[4], header[5]]));
            let mut pdu = vec![0u8; length - 1];
            stream.read_exact(&mut pdu).unwrap();
            let reply = [
                header[0],
                header[1],
                0,
                0,
                0,
                3,
                header[6],
                pdu[0] | 0x80,
                0x04,
            ];
            stream.write_all(&reply).unwrap();
            (u16::from_be_bytes([header[2], header[3]]), header[6], pdu)
        })
        .collect()
}

#[tokio::test]
async fn a_slave_dropping_the_link_closes_the_session() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let slave = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut header = [0u8; 7];
        stream.read_exact(&mut header).unwrap();
        // Hang up instead of answering.
    });

    let session = Session::connect_tcp(
        TcpParams::new("127.0.0.1", port).with_response_timeout(Duration::from_secs(5)),
    )
    .await
    .unwrap();
    let first = session
        .execute(1, ReadHoldingRegisters::new(0, 1).unwrap())
        .await;
    slave.join().unwrap();
    assert!(matches!(
        first,
        Err(Error::Transport(TransportError::ConnectionLost(_)))
    ));
    assert!(session.is_closed());
    let second = session
        .execute(1, ReadHoldingRegisters::new(0, 1).unwrap())
        .await;
    assert!(matches!(second, Err(Error::SessionClosed)));
}

#[tokio::test]
async fn the_pdu_shown_for_a_request_is_the_pdu_on_the_wire() {
    // The worked examples of the MODBUS Application Protocol v1.1b3, §6.
    let coils = [
        true, false, true, true, false, false, true, true, true, false,
    ];
    let requests: Vec<Request> = vec![
        ReadCoils::new(19, 19).unwrap().into(),
        ReadDiscreteInputs::new(196, 22).unwrap().into(),
        ReadHoldingRegisters::new(107, 3).unwrap().into(),
        ReadInputRegisters::new(8, 1).unwrap().into(),
        WriteSingleCoil::new(172, true).into(),
        WriteSingleCoil::new(172, false).into(),
        WriteSingleRegister::new(1, 3).into(),
        WriteMultipleCoils::new(19, coils.to_vec()).unwrap().into(),
        WriteMultipleRegisters::new(1, vec![0x000A, 0x0102])
            .unwrap()
            .into(),
        ReadWriteMultipleRegisters::new(3, 6, 14, vec![0x00FF; 3])
            .unwrap()
            .into(),
    ];
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let count = requests.len();
    let slave = thread::spawn(move || capture_requests(listener, count));

    let session = Session::connect_tcp(
        TcpParams::new("127.0.0.1", port).with_response_timeout(Duration::from_millis(300)),
    )
    .await
    .unwrap();
    for request in &requests {
        let result = session.execute(9, request.clone()).await;
        assert!(matches!(
            result,
            Err(Error::Transport(TransportError::Exception(
                ModbusException::ServerDeviceFailure
            )))
        ));
    }

    let seen = slave.join().unwrap();
    assert_eq!(seen.len(), count);
    for (request, (protocol, unit, pdu)) in requests.iter().zip(seen) {
        assert_eq!(protocol, 0);
        assert_eq!(unit, 9);
        assert_eq!(pdu, request.pdu(), "{request}");
    }
}

#[tokio::test]
async fn tcp_unit_identifier_defaults_to_ff_on_the_wire() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let slave = thread::spawn(move || capture_requests(listener, 1));

    let session = Session::connect_tcp(
        TcpParams::new("127.0.0.1", port).with_response_timeout(Duration::from_millis(300)),
    )
    .await
    .unwrap();
    let result = session
        .execute(
            modbust_core::device::DEFAULT_UNIT_ID,
            ReadHoldingRegisters::new(0, 1).unwrap(),
        )
        .await;
    assert!(matches!(
        result,
        Err(Error::Transport(TransportError::Exception(
            ModbusException::ServerDeviceFailure
        )))
    ));

    let seen = slave.join().unwrap();
    assert_eq!(seen[0].1, 0xFF);
}
