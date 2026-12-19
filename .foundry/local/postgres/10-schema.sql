-- Same schema as src/applications/lambda/rds-seeder-python/index.py (create_tables).
CREATE TABLE transactions (
    id SERIAL PRIMARY KEY,
    pet_id VARCHAR(10) NOT NULL,
    pet_type VARCHAR(10) NOT NULL,
    user_id VARCHAR(10) NOT NULL,
    transaction_id VARCHAR(50) NOT NULL,
    adoption_date TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP,
    status VARCHAR(20) DEFAULT 'completed',
    notes TEXT
);
CREATE TABLE users (
    user_id VARCHAR(10) PRIMARY KEY,
    full_name VARCHAR(255),
    email VARCHAR(255) NOT NULL,
    address VARCHAR(255) NOT NULL,
    created_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP
);
